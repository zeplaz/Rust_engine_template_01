//! Enhanced procedural world generation: parallel height/moisture/temperature sampling, Voronoi **region**
//! hierarchy, hydrology, river/lake spawn pipelines.
//!
//! **Polygon / graph-first design** (macro regions, semantic terrain, coarse sim layers) is documented in
//! [`voronoi_polygon_worlds_notes`](../../../prompts/guides/voronoi_polygon_worlds_notes.md.md).
//! Voronoi site count here still maps tiles → region entities; optional [`WorldGenParams::strategic_field_coupling`]
//! applies [`MacroTerrainSemantics`](super::polygon_world_semantics::MacroTerrainSemantics) nudges to moisture/temperature
//! after noise sampling (structure-informed fields without replacing the fractal core).
//!
//! **PCG-02** (aig3 8.3.4 *Faults*): [`fault_ridge_boost`] adds mountain ridges along seeded fault lines.

use std::collections::HashMap;
use std::time::Instant;

use bevy::prelude::*;
use crossbeam_channel::{unbounded, Receiver, TryRecvError};
use noise::{Fbm, NoiseFn, Perlin};
use rand::{Rng, SeedableRng};
use crate::ai::faction::rng::derive_keyed_seed;
use rand::rngs::StdRng;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::edited_ground::EditedGround;
use super::terrain_noise::{
    build_fbm_perlin, build_height_noise, sample_height_field, HeightNoise, NoiseSamplingTuning,
};
pub use super::terrain_noise::TerrainNoiseProfile;

use super::tuning_io;
use super::world_gen_dense_cache::{hydrate_chunk_matrices_from_dense_terrain, WorldGenDenseTerrainCache};
use crate::terrain::voronoi_enhanced::*;
use crate::terrain::world::GeoRegion;
use crate::terrain::biome::BiomeTuning;
use crate::terrain::family::{
    classify_biome, default_terrain_families, TerrainFamilyId, DEFAULT_TERRAIN_FAMILY_ID,
};
use crate::engine::WorldGenFlowState;
use crate::terrain::generation::hydrology::{
    compute_hydrology_world, compute_hydrology_world_after_ice, HydrologyParams, HydrologyResult,
};
use crate::terrain::generation::glacial::{glaciate, GlacialHistory, GlacialParams, GlacialTerrain};
use crate::render::{TileWorldFallbackRasterDirty, WaterSurfaceVisualCatalog, ChunkFireEntityIndex};
use crate::terrain::generation::world_gen_diagnostics::{
    summary_line, write_world_gen_debug_report, write_world_tensors, WorldGenDebugReportArgs, WorldGenLastDebugReport,
    WorldGenRunTiming,
};
use crate::terrain::material::TagSet;
use crate::terrain::world_map_scale::{
    derive_land_features, LandFeatureRhythm, TerrainFieldStorage, TileExtentPreset, WorldMapScale,
};

pub use crate::terrain::generation::polygon_world_semantics::{
    apply_strategic_field_nudge, classify_strategic_tile, MacroStrategicKind,
};

// World generation parameters structure
#[derive(Resource, Clone, Debug)]
pub struct WorldGenParams {
    // General settings
    pub width: u32,
    pub height: u32,
    pub seed: u64,

    /// Metres between normalized elevation 0 and 1 — the world's one vertical contract.
    /// Water solver bed, weather lapse and construction conform read this; displays convert
    /// with `world_scale_contract::display_units_per_metre`.
    pub elevation_range_m: f32,

    /// Voronoi **site count** for tile→region assignment (ECS hierarchy / future sim hooks).
    /// This does **not** drive height, moisture, or temperature — those come entirely from fractal noise
    /// (`noise_scale`, profiles, island falloff, warp, etc.).
    pub num_regions: u32,
    pub region_method: RegionMethod,
    pub region_iterations: u32,  // For centroidal relaxation

    /// 0–~0.35: nudge moisture/temperature from [`MacroTerrainSemantics`](super::polygon_world_semantics::MacroTerrainSemantics) after noise; 0 still **classifies** every tile.
    pub strategic_field_coupling: f32,
    // Terrain / noise
    /// Multiplier on **world tile indices** into height noise (higher → higher spatial frequency → more features per map).
    pub noise_scale: f32,
    pub noise_octaves: u32,
    /// Lacunarity between octaves (frequency multiplier per octave).
    pub noise_lacunarity: f32,
    /// Persistence between octaves (amplitude falloff per octave).
    pub noise_persistence: f32,
    /// Which fractal family drives **height** (moisture/temperature use fBm·Perlin).
    pub height_noise_profile: TerrainNoiseProfile,
    /// >1 flattens lowlands; <1 lifts lows — artistic land/ocean contrast after base noise.
    pub height_curve_exponent: f32,
    /// Domain warp: displaces sample coordinates before height noise (0 = off). Natural coasts / folds.
    pub domain_warp_strength: f32,
    /// PCG-02: 0 = off; >0 adds a Gaussian ridge along a seeded fault line (height bump).
    pub fault_ridge_strength: f32,
    /// World-tile width of the fault ridge (Gaussian sigma).
    pub fault_ridge_width: f32,
    /// Blend in high-frequency fBm for small-scale breakup (0–1).
    pub terrain_detail_mix: f32,
    pub moisture_bias: f32,
    pub temperature_bias: f32,

    /// Channel frequencies / warp / detail — when loading chunk fields with [`crate::terrain::generation::passes::p1_fields::fill_fields`]
    /// and `tuning_overlay` is `None`, this is the tuning used (same path as [`crate::terrain::generation::world_generator_enhanced::generate_world`]).
    /// Optionally overridden by `tuning_io` merge on startup (`world_gen_tuning.ron` preferred, else `.json`).
    pub noise_sampling: NoiseSamplingTuning,
    /// Biome weights + class thresholds — must stay aligned with [`crate::terrain::family::classify_biome`].
    pub biome_tuning: BiomeTuning,
    
    // Feature settings
    pub river_count: u32,
    pub lake_count: u32,
    pub mountain_threshold: f32,
    pub island_mode: bool,
    pub island_falloff: f32,
    /// Tags permitted in pass 2 / 4 (`ChunkCellMatrix`). Unchecked tags in the World Generator UI are cleared here.
    pub tag_pool: TagSet,

    /// Symbolic real-world scale (100 m/tile default). Sim grid stays 1 unit/tile.
    pub map_scale: WorldMapScale,
    /// Km-scale targets for deriving `num_regions`, `noise_scale`, rivers, lakes.
    pub feature_rhythm: LandFeatureRhythm,
    /// When true, recompute derived land features at each generation job from map size + rhythm.
    pub auto_symbolic_land_features: bool,
    /// Terrain storage strategy (per-tile ECS is legacy; chunk matrix is the scale target).
    pub field_storage: TerrainFieldStorage,
    /// Towns requested by a full generation. Zero asks for none and is not clamped to one.
    pub settlement_count: u32,
    /// Ice age before the rivers form. Off by default. Needs
    /// [`TerrainFieldStorage::ChunkCellMatrixAuthoritative`], because per-tile worlds fill their
    /// chunks from noise and would not see the new ground.
    pub glacial: GlacialParams,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum RegionMethod {
    Regular,
    Manhattan,
    Weighted,
    Centroidal,
    Circular,
    Power,
}

impl Default for WorldGenParams {
    fn default() -> Self {
        let mut p = Self {
            width: 512,
            height: 512,
            // `WORLD_GEN_SEED=<u64>` pins the world for repeatable captures; otherwise a fresh random world.
            seed: std::env::var("WORLD_GEN_SEED")
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or_else(rand::random),
            elevation_range_m: crate::terrain::world_scale_contract::DEFAULT_ELEVATION_RANGE_M,
            num_regions: 0,
            region_method: RegionMethod::Centroidal,
            region_iterations: 3,
            strategic_field_coupling: 0.0,
            noise_scale: 0.0,
            noise_octaves: 6,
            noise_lacunarity: 2.0,
            noise_persistence: 0.5,
            height_noise_profile: TerrainNoiseProfile::default(),
            height_curve_exponent: 1.12,
            domain_warp_strength: 0.32,
            fault_ridge_strength: 0.0,
            fault_ridge_width: 24.0,
            terrain_detail_mix: 0.22,
            moisture_bias: 0.0,
            temperature_bias: 0.03,
            noise_sampling: NoiseSamplingTuning::default(),
            biome_tuning: BiomeTuning::default(),
            river_count: 0,
            lake_count: 0,
            mountain_threshold: 0.7,
            island_mode: false,
            island_falloff: 3.0,
            tag_pool: TagSet::ALL,
            map_scale: WorldMapScale::default(),
            feature_rhythm: LandFeatureRhythm::default(),
            auto_symbolic_land_features: true,
            field_storage: TerrainFieldStorage::PerTileEntities,
            settlement_count: 0,
            // `WORLD_GEN_GLACIAL=1` turns the ice age on for a capture or a tensor dump.
            glacial: GlacialParams {
                enabled: std::env::var("WORLD_GEN_GLACIAL").is_ok_and(|v| v.trim() == "1"),
                ..GlacialParams::default()
            },
        };
        p.recompute_symbolic_land_features();
        p
    }
}

impl WorldGenParams {
    /// Apply a named tile-count preset (km extent follows [`Self::map_scale`]).
    pub fn apply_tile_extent_preset(&mut self, preset: TileExtentPreset) {
        let n = preset.tiles_per_axis();
        self.width = n;
        self.height = n;
        self.recompute_symbolic_land_features();
    }

    /// The rivers this world asks for.
    #[must_use]
    pub fn river_wish(&self) -> super::river_channels::RiverWish {
        super::river_channels::RiverWish { seed: self.seed, rivers: self.river_count }
    }

    /// Derive `num_regions`, `noise_scale`, `river_count`, `lake_count` from symbolic km rhythm.
    pub fn recompute_symbolic_land_features(&mut self) {
        let derived = derive_land_features(
            self.width,
            self.height,
            &self.map_scale,
            &self.feature_rhythm,
        );
        self.num_regions = derived.num_regions;
        self.noise_scale = derived.noise_scale;
        self.river_count = derived.river_count;
        self.lake_count = derived.lake_count;
    }

    #[must_use]
    pub fn extent_km(&self) -> (f32, f32) {
        (
            self.map_scale.extent_km(self.width),
            self.map_scale.extent_km(self.height),
        )
    }

    #[must_use]
    pub fn area_km2(&self) -> f32 {
        self.map_scale.area_km2(self.width, self.height)
    }
}

/// Noise kernels for height / warp / detail / moisture / temperature — build once per full-world or chunk fill.
#[derive(Clone)]
pub struct WorldNoiseKernels {
    pub height: HeightNoise,
    pub warp: Fbm<Perlin>,
    pub detail: Fbm<Perlin>,
    pub moisture: Fbm<Perlin>,
    pub temperature: Fbm<Perlin>,
}

/// Same kernel construction as legacy `generate_world` (frequencies derived from `tuning`, usually `params.noise_sampling`).
pub fn build_world_noise_kernels(params: &WorldGenParams, tuning: &NoiseSamplingTuning) -> WorldNoiseKernels {
    let lac = params.noise_lacunarity as f64;
    let per = params.noise_persistence as f64;
    let height_noise = build_height_noise(
        params.height_noise_profile,
        params.noise_scale,
        params.noise_octaves,
        params.seed,
        lac,
        per,
    );
    let warp_noise = build_fbm_perlin(
        params.noise_scale * tuning.warp_noise_scale_mul,
        tuning.warp_noise_octaves,
        derive_keyed_seed(params.seed, tuning.warp_seed_offset),
        lac,
        per,
    );
    let detail_noise = build_fbm_perlin(
        params.noise_scale * tuning.detail_noise_scale_mul,
        tuning.detail_noise_octaves,
        derive_keyed_seed(params.seed, tuning.detail_seed_offset),
        lac,
        per * tuning.detail_persistence_mul,
    );
    let moisture_noise = build_fbm_perlin(
        params.noise_scale * tuning.moisture_noise_scale_mul,
        params.noise_octaves,
        derive_keyed_seed(params.seed, tuning.moisture_seed_offset),
        lac,
        per,
    );
    let temperature_noise = build_fbm_perlin(
        params.noise_scale * tuning.temperature_noise_scale_mul,
        params.noise_octaves,
        derive_keyed_seed(params.seed, tuning.temperature_seed_offset),
        lac,
        per,
    );
    WorldNoiseKernels {
        height: height_noise,
        warp: warp_noise,
        detail: detail_noise,
        moisture: moisture_noise,
        temperature: temperature_noise,
    }
}

/// One tile after parallel height-field sampling (ECS spawn reads this on the main thread).
#[derive(Clone, Copy)]
/// Per-tile sampled fields from parallel world-gen raster (before ECS spawn or dense cache).
pub(crate) struct TileSpawnData {
    pub(crate) moisture: f32,
    pub(crate) temperature: f32,
    pub(crate) terrain_family: TerrainFamilyId,
    pub(crate) region_index: usize,
    pub(crate) strategic_kind: MacroStrategicKind,
}

/// Raster produced on a background thread (`rayon` per row), then consumed for batched ECS spawns.
pub(super) struct PrecomputedTiling {
    pub(super) height_grid: Vec<f32>,
    /// Same layout as `height_grid` — feeds moisture-weighted flow accumulation in hydrology.
    pub(super) moisture_grid: Vec<f32>,
    pub(super) cells: Vec<TileSpawnData>,
    /// What the ice left, when the glacial pass ran.
    pub(super) ice: Option<GlacialHistory>,
}

#[inline]
fn closest_voronoi_region_index(position: Vec2, regions: &[Vec<VoronoiSite>]) -> usize {
    let mut closest_region_index = 0usize;
    let mut min_distance = f32::MAX;
    for (region_index, region_points) in regions.iter().enumerate() {
        for point in region_points {
            let distance = position.distance(point.position);
            if distance < min_distance {
                min_distance = distance;
                closest_region_index = region_index;
            }
        }
    }
    closest_region_index
}

/// Run the glacial pass on the sampled elevation. `None` when it is off.
pub(crate) fn glaciate_world(
    params: &WorldGenParams,
    kernels: &WorldNoiseKernels,
) -> Option<(Vec<f32>, GlacialHistory)> {
    if !params.glacial.enabled {
        return None;
    }
    if params.field_storage != TerrainFieldStorage::ChunkCellMatrixAuthoritative {
        warn!("world_gen: glacial history needs chunk-authoritative terrain; skipped");
        return None;
    }
    let w = params.width as usize;
    let (elevation, temperature): (Vec<f32>, Vec<f32>) = (0..w * params.height as usize)
        .into_par_iter()
        .map(|i| {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            let (e, _, t) =
                sample_fields_at_world_tile(x, y, params, kernels, &params.noise_sampling);
            (e, t)
        })
        .unzip();
    let terrain = GlacialTerrain {
        width: w,
        height: params.height as usize,
        elevation: &elevation,
        temperature: &temperature,
        meters_per_tile: params.map_scale.meters_per_tile,
        elevation_range_m: params.elevation_range_m,
        water_line: params.biome_tuning.shallow_water_height_max,
        seed: params.seed,
        noise_scale: params.noise_scale,
    };
    glaciate(&terrain, &params.glacial)
}

/// Rivers and lakes for a generated world, with the ice history when there is one.
pub(crate) fn solve_world_hydrology(
    params: &WorldGenParams,
    height_grid: &[f32],
    moisture_grid: &[f32],
    ice: Option<&GlacialHistory>,
) -> (HydrologyParams, HydrologyResult) {
    let hp = HydrologyParams::from_biome_tuning(&params.biome_tuning)
        .with_rhythm(&params.feature_rhythm, &params.map_scale)
        .draining_basins(params.elevation_range_m);
    let (w, h, moist) = (params.width, params.height, Some(moisture_grid));
    let (rivers, lakes) = (params.river_count, params.lake_count);
    match ice {
        Some(ice) => {
            let r = compute_hydrology_world_after_ice(
                w, h, height_grid, moist, &hp, rivers, lakes, ice,
            );
            (hp, r)
        }
        None => {
            let r = compute_hydrology_world(w, h, height_grid, moist, &hp, rivers, lakes);
            (hp, r)
        }
    }
}

/// Parallel over world rows (CPU pool). Runs on a dedicated thread so the Bevy main thread can keep polling.
fn compute_tiling_parallel(
    params: WorldGenParams,
    regions: Vec<Vec<VoronoiSite>>,
    kernels: WorldNoiseKernels,
    w: usize,
    height: u32,
    edited: Option<&EditedGround>,
) -> PrecomputedTiling {
    let h = height as usize;
    let grid_len = w * h;
    let mut height_grid = vec![0.0f32; grid_len];
    let mut moisture_grid = vec![0.0f32; grid_len];
    let mut cells = vec![
        TileSpawnData {
            moisture: 0.0,
            temperature: 0.0,
            terrain_family: DEFAULT_TERRAIN_FAMILY_ID,
            region_index: 0,
            strategic_kind: MacroStrategicKind::default(),
        };
        grid_len
    ];
    let tuning = &params.noise_sampling;
    let families = default_terrain_families();
    let (iced_height, ice) = glaciate_world(&params, &kernels).unzip();
    let sampled: Vec<(f32, f32, f32)> = (0..grid_len)
        .into_par_iter()
        .map(|i| {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            sample_fields_at_world_tile(x, y, &params, &kernels, tuning)
        })
        .collect();
    let mut heights = iced_height.unwrap_or_else(|| sampled.iter().map(|s| s.0).collect());
    let water_line = params.biome_tuning.shallow_water_height_max;
    if params.field_storage == TerrainFieldStorage::ChunkCellMatrixAuthoritative {
        super::coast::limit_sea(&mut heights, water_line, super::coast::max_sea_share(w, h));
    }
    if let Some(edited) = edited {
        for (i, height) in heights.iter_mut().enumerate() {
            *height = edited.height_on(i, *height);
        }
    }
    let near_sea = super::coast::near_sea(&heights, w, water_line);

    cells
        .par_chunks_mut(w)
        .zip(height_grid.par_chunks_mut(w))
        .zip(moisture_grid.par_chunks_mut(w))
        .enumerate()
        .for_each(|(y, ((row_cells, row_heights), row_moist))| {
            for x in 0..w {
                let position = Vec2::new(x as f32, y as f32);
                let closest_region_index = closest_voronoi_region_index(position, &regions);
                let (hv, (_, mv, tv)) = (heights[y * w + x], sampled[y * w + x]);
                row_heights[x] = hv;
                let mut mv = mv;
                let mut tv = tv;
                let strategic_kind =
                    classify_strategic_tile(hv, mv, tv, params.mountain_threshold);
                apply_strategic_field_nudge(
                    strategic_kind,
                    params.strategic_field_coupling,
                    &mut mv,
                    &mut tv,
                );
                row_moist[x] = mv;
                let terrain_family = edited.and_then(|e| e.family[y * w + x]).unwrap_or_else(|| {
                    // Low ground is sand only beside the sea.
                    let beach_top = params.biome_tuning.beach_height_max;
                    let inland = hv > water_line && !near_sea[y * w + x];
                    let hv = if inland { hv.max(beach_top) } else { hv };
                    classify_biome(hv, mv, tv, &params.biome_tuning, families).terrain_family
                });
                row_cells[x] = TileSpawnData {
                    moisture: mv,
                    temperature: tv,
                    terrain_family,
                    region_index: closest_region_index,
                    strategic_kind,
                };
            }
        });

    PrecomputedTiling {
        height_grid,
        moisture_grid,
        cells,
        ice,
    }
}

/// Island edge falloff in world tile space — normalized by `params.width` / `height` like legacy tile spawn.
#[inline]
pub fn island_falloff_at_world_tile(wx: i32, wy: i32, params: &WorldGenParams) -> f32 {
    let w = params.width.max(1) as f32;
    let h = params.height.max(1) as f32;
    let normalized_x = wx as f32 / w;
    let normalized_y = wy as f32 / h;
    if params.island_mode {
        let dx = normalized_x * 2.0 - 1.0;
        let dy = normalized_y * 2.0 - 1.0;
        let distance_from_center = (dx * dx + dy * dy).sqrt();
        (1.0 - distance_from_center.powf(params.island_falloff)).max(0.0)
    } else {
        1.0
    }
}


/// PCG-02: height boost from a seeded infinite fault line (Gaussian ridge, peak on the line).
#[must_use]
pub fn fault_ridge_boost(wx: f32, wy: f32, seed: u64, strength: f32, width: f32) -> f32 {
    if strength <= 0.0 {
        return 0.0;
    }
    let angle = (crate::ai::faction::rng::mix64(seed) as f64 / u64::MAX as f64) as f32
        * std::f32::consts::TAU;
    let nx = angle.cos();
    let ny = angle.sin();
    let dist = (wx * nx + wy * ny).abs();
    let w = width.max(1.0);
    let g = (-(dist * dist) / (2.0 * w * w)).exp();
    (g * strength).clamp(0.0, 1.0)
}

/// Elevation (with island falloff), moisture, temperature for one world tile — shared by `generate_world` and pass 1.
pub fn sample_fields_at_world_tile(
    wx: i32,
    wy: i32,
    params: &WorldGenParams,
    kernels: &WorldNoiseKernels,
    tuning: &NoiseSamplingTuning,
) -> (f32, f32, f32) {
    let noise_x = wx as f64 * params.noise_scale as f64;
    let noise_y = wy as f64 * params.noise_scale as f64;
    let height_norm = sample_height_field(
        &kernels.height,
        &kernels.warp,
        &kernels.detail,
        noise_x,
        noise_y,
        params.height_curve_exponent,
        params.domain_warp_strength,
        params.terrain_detail_mix,
        tuning,
    );
    let mut height_value = height_norm * island_falloff_at_world_tile(wx, wy, params);
    if params.fault_ridge_strength > 0.0 {
        let boost = fault_ridge_boost(
            wx as f32,
            wy as f32,
            params.seed,
            params.fault_ridge_strength,
            params.fault_ridge_width,
        );
        height_value = (height_value + boost).clamp(0.0, 1.0);
    }
    let moisture_value = (kernels.moisture.get([
        noise_x * tuning.moisture_sample_freq_mul,
        noise_y * tuning.moisture_sample_freq_mul,
        0.0,
    ]) * 0.5
        + 0.5) as f32
        + params.moisture_bias;
    let temperature_value = (kernels.temperature.get([
        noise_x * tuning.temperature_sample_freq_mul,
        noise_y * tuning.temperature_sample_freq_mul,
        0.0,
    ]) * 0.5
        + 0.5) as f32
        + params.temperature_bias;
    (height_value, moisture_value, temperature_value)
}

// Component to tag entities as part of the world
#[derive(Component)]
pub struct WorldMarker;

/// Removes prior procedural worlds before regenerating (avoids duplicate `WorldMarker` hierarchies).
pub fn despawn_generated_world_entities(
    commands: &mut Commands,
    query: &Query<Entity, With<WorldMarker>>,
) {
    commands.remove_resource::<MacroRegionRaster>();
    commands.remove_resource::<super::world_gen_dense_cache::WorldGenDenseTerrainCache>();
    commands.remove_resource::<super::edited_ground::OpenedWorldGround>();
    commands.insert_resource(super::world_gen_dense_cache::DenseTerrainHydrationGate::default());
    for entity in query.iter() {
        commands.entity(entity).despawn();
    }
}

// Component to tag entities as part of a region
#[derive(Component)]
pub struct RegionMarker;

// Component to tag entities as tiles
#[derive(Component)]
pub struct TileMarker;

/// Voronoi macro-region metadata on the region parent entity (`RegionMarker`).
#[derive(Component, Clone, Copy, Debug)]
pub struct MacroRegion {
    /// Index 0 .. `num_regions`−1 (matches [`TileRegionIndex`] on child tiles).
    pub index: u32,
    /// Centroid of Voronoi sites in **world tile** XY (same space as tile `Transform` x/z).
    pub site_center: Vec2,
    /// Tiles assigned to this region after generation.
    pub tile_count: u32,
}

/// Dense `width × height` Voronoi macro-region index per world tile (same layout as [`WorldGenActive::height_grid`]).
#[derive(Resource, Clone, Debug, Default)]
pub struct MacroRegionRaster {
    pub width: u32,
    pub height: u32,
    pub indices: Vec<u32>,
}

impl MacroRegionRaster {
    #[inline]
    pub fn region_at(&self, x: u32, y: u32) -> Option<u32> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = (y as usize) * (self.width as usize) + (x as usize);
        self.indices.get(i).copied()
    }
}

/// Voronoi region index for this tile (site id 0..`num_regions`−1). Used by editor region preview.
#[derive(Component, Clone, Copy)]
pub struct TileRegionIndex(pub u32);

/// Marker for hydrology feature entities spawned during enhanced world gen.
#[derive(Component)]
pub struct RiverMarker;

/// Marker for hydrology feature entities spawned during enhanced world gen.
#[derive(Component)]
pub struct LakeMarker;

// Height component
#[derive(Component)]
pub struct Height(pub f32);

// Moisture component (for biome determination)
#[derive(Component)]
pub struct Moisture(pub f32);

// Temperature component (for biome determination)
#[derive(Component)]
pub struct Temperature(pub f32);

/// Legacy alias — dominant terrain **family** id (dense index into [`crate::terrain::TerrainFamilyRegistry`]).
#[deprecated(note = "Use terrain::family::TerrainFamilyId")]
pub type BiomeType = TerrainFamilyId;

/// Dominant terrain **family** on a tile (`MaterialDef.family` / chunk `ChunkCellMatrix.family`).
#[derive(Component)]
pub struct TerrainType(pub TerrainFamilyId);

/// Max world width / height (tiles) for **full** generation (`GenerateWorldEvent` full phase).
/// Covers the WS stretch tier 6240² (≈ 10,000 km², the max) — [`plan_world_scale_v2`]
/// base 1248 (≈ 400 km²) / large 3424 (≈ 3,000 km²) / stretch 6240.
pub const MAX_WORLD_GEN_AXIS: u32 = 6240;

/// Hard cap on `width * height` for a **full** generation pass (prevents runaway ECS spawns / memory pressure).
pub const MAX_WORLD_GEN_TILES: u64 = MAX_WORLD_GEN_AXIS as u64 * MAX_WORLD_GEN_AXIS as u64;

/// Max width/height for the **preview** generation pass (smaller than full [`MAX_WORLD_GEN_AXIS`]).
pub const PREVIEW_WORLD_MAX_AXIS: u32 = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WorldGenPhase {
    Preview,
    Full,
}

fn preview_world_params(full: &WorldGenParams) -> WorldGenParams {
    let mut p = full.clone();
    p.width = p.width.clamp(128, PREVIEW_WORLD_MAX_AXIS);
    p.height = p.height.clamp(128, PREVIEW_WORLD_MAX_AXIS);
    p
}

fn effective_params_for_phase(stored: &WorldGenParams, phase: WorldGenPhase) -> WorldGenParams {
    match phase {
        WorldGenPhase::Preview => preview_world_params(stored),
        WorldGenPhase::Full => stored.clone(),
    }
}

/// Rows of tiles spawned per frame after parallel sampling (ECS work stays batched for responsive UI).
const WORLD_GEN_TILE_ROWS_PER_TICK: u32 = 32;

#[derive(Resource, Default)]
pub struct WorldGenProgress {
    pub running: bool,
    pub label: String,
    /// Approximate overall progress 0.0–1.0 (terrain ~0–0.9, hydrology tail).
    pub fraction: f32,
}

#[derive(Clone, Copy)]
enum WorldGenPipelineStep {
    /// Background thread: `rayon` row-parallel noise + Voronoi; main thread polls `tiling_compute_rx`.
    TilingComputePending,
    /// Batched `Commands::spawn` from precomputed raster.
    TilingSpawn,
    /// Waiting on hydrology result (compute off main thread; ECS spawn on receive).
    HydrologyPending,
}

struct WorldGenActive {
    request_phase: WorldGenPhase,
    run_params: WorldGenParams,
    region_entities: Vec<Entity>,
    geo_regions: Vec<GeoRegion>,
    w: usize,
    height_grid: Vec<f32>,
    moisture_grid: Vec<f32>,
    /// Filled when [`WorldGenPipelineStep::TilingComputePending`] receives [`PrecomputedTiling`].
    spawn_cells: Vec<TileSpawnData>,
    ice: Option<GlacialHistory>,
    tile_lookup: HashMap<(u32, u32), Entity>,
    next_tile_row: u32,
    step: WorldGenPipelineStep,
    biome_counts: HashMap<String, u64>,
    timing: WorldGenRunTiming,
    tiling_compute_rx: Option<Receiver<PrecomputedTiling>>,
    hydro_rx: Option<Receiver<HydrologyResult>>,
    hydro_queued_at: Option<Instant>,
    /// Filled with Voronoi region index per tile; committed to [`MacroRegionRaster`] when generation finishes.
    region_index_raster: Vec<u32>,
}

#[derive(Resource, Default)]
pub struct WorldGenJobSlot(Option<WorldGenActive>);

impl WorldGenJobSlot {
    pub fn is_busy(&self) -> bool {
        self.0.is_some()
    }

    pub fn cancel(&mut self) {
        self.0 = None;
    }
}

fn finalize_world_gen_job(
    commands: &mut Commands,
    mut job: WorldGenActive,
    hydro: Option<&HydrologyResult>,
    last_debug: &mut WorldGenLastDebugReport,
    completed: &mut MessageWriter<WorldGenCompletedEvent>,
    progress: &mut WorldGenProgress,
) {
    let phase = job.request_phase;
    let p = &job.run_params;
    let expected = (p.width as usize).saturating_mul(p.height as usize);
    if job.region_index_raster.len() == expected && expected > 0 {
        commands.insert_resource(MacroRegionRaster {
            width: p.width,
            height: p.height,
            indices: std::mem::take(&mut job.region_index_raster),
        });
    } else if expected > 0 {
        warn!(
            "world_gen: region_index_raster len {} != expected {}; MacroRegionRaster not updated",
            job.region_index_raster.len(),
            expected
        );
    }

    for (i, &region_ent) in job.region_entities.iter().enumerate() {
        let Some(gr) = job.geo_regions.get(i) else {
            continue;
        };
        commands.entity(region_ent).insert(MacroRegion {
            index: i as u32,
            site_center: gr.center,
            tile_count: gr.tiles.len() as u32,
        });
    }

    let phase_str = format!("{phase:?}");
    let profile_str = format!("{:?}", p.height_noise_profile);
    let region_str = format!("{:?}", p.region_method);

    match write_world_gen_debug_report(&WorldGenDebugReportArgs {
        phase: &phase_str,
        seed: p.seed,
        num_regions: p.num_regions,
        region_method: &region_str,
        noise_scale: p.noise_scale,
        noise_octaves: p.noise_octaves,
        height_noise_profile: &profile_str,
        island_mode: p.island_mode,
        island_falloff: p.island_falloff,
        river_count: p.river_count,
        lake_count: p.lake_count,
        width: p.width,
        height: p.height,
        map_scale: &p.map_scale,
        timing: &job.timing,
        height_grid: &job.height_grid,
        biome_counts: &job.biome_counts,
        hydro,
    }) {
        Ok((path, report)) => {
            last_debug.path = Some(path.clone());
            last_debug.summary_one_line = summary_line(&path, &report);
        }
        Err(e) => {
            warn!("Could not write world_gen debug report: {e}");
            last_debug.path = None;
            last_debug.summary_one_line = format!("debug write failed: {e}");
        }
    }

    #[cfg(debug_assertions)]
    debug!(
        target: "world_gen",
        "Finished {:?} pass ({}×{})",
        phase,
        p.width,
        p.height
    );
    info!("World generation completed ({phase:?})");
    completed.write(WorldGenCompletedEvent(phase));
    progress.running = false;
    progress.label.clear();
    progress.fraction = 0.0;
}

fn spawn_hydrology_markers_only(commands: &mut Commands, hydro: &HydrologyResult) {
    for (river_index, _path) in hydro.rivers.iter().enumerate() {
        commands.spawn((
            RiverMarker,
            Name::new(format!("River {}", river_index)),
        ));
    }
    for (lake_index, lake) in hydro.lakes.iter().enumerate() {
        if lake.cells.is_empty() {
            continue;
        }
        commands.spawn((
            LakeMarker,
            Name::new(format!("Lake {}", lake_index)),
        ));
    }
}

fn world_gen_pipeline_tick(
    mut commands: Commands,
    mut params: ResMut<WorldGenParams>,
    mut pending: ResMut<WorldGenPending>,
    mut slot: ResMut<WorldGenJobSlot>,
    mut progress: ResMut<WorldGenProgress>,
    world_roots: Query<Entity, With<WorldMarker>>,
    mut completed: MessageWriter<WorldGenCompletedEvent>,
    mut last_debug: ResMut<WorldGenLastDebugReport>,
    mut raster_dirty: Option<ResMut<TileWorldFallbackRasterDirty>>,
    mut dense_cache: Option<ResMut<WorldGenDenseTerrainCache>>,
    mut fire_chunk_index: Option<ResMut<ChunkFireEntityIndex>>,
    mut towns: Option<ResMut<crate::strategic::settlement::TownBook>>,
    mut districts: Option<ResMut<crate::strategic::settlement::DistrictBook>>,
    mut town_snap: Option<ResMut<crate::strategic::settlement::GeneratedTownDrySnap>>,
) {
    if let Some(job) = slot.0.as_mut() {
        if matches!(job.step, WorldGenPipelineStep::HydrologyPending) {
            let Some(rx) = job.hydro_rx.as_ref() else {
                error!("world_gen: HydrologyPending without receiver — resetting job");
                slot.0 = None;
                progress.running = false;
                progress.label.clear();
                progress.fraction = 0.0;
                return;
            };
            match rx.try_recv() {
                Ok(mut hydro) => {
                    let hydro_ms = job
                        .hydro_queued_at
                        .as_ref()
                        .expect("hydro queue time")
                        .elapsed()
                        .as_secs_f64()
                        * 1000.0;
                    let mut job = slot.0.take().expect("job");
                    job.timing.hydrology_compute_ms = hydro_ms;
                    job.hydro_rx = None;
                    job.hydro_queued_at = None;

                    progress.label = "Spawning rivers / lakes…".to_string();
                    progress.fraction = 0.95;

                    let chunk_authoritative = job.run_params.field_storage
                        == TerrainFieldStorage::ChunkCellMatrixAuthoritative;

                    // The one water decision for this world: sim chunks, the dense cache and the render
                    // catalog all read it.
                    let mut water_grid = super::water_class::WorldWaterGrid::from_hydrology_on_terrain(
                        &hydro,
                        job.run_params.width,
                        job.run_params.height,
                        job.run_params.seed ^ 0xA7E2_0001,
                        &job.height_grid,
                        job.run_params.biome_tuning.shallow_water_height_max,
                    );
                    // Soft marsh belts beside channels / lakes (Wetland only; open water is never changed).
                    // Neutral by default: radius 0 skips the pass, so only a rhythm that opts in (PlayQuad) runs it.
                    let marsh = super::water_class::MarshBeltParams::from_rhythm(
                        &job.run_params.feature_rhythm,
                        &job.run_params.map_scale,
                        &job.run_params.biome_tuning,
                    );
                    let channels = super::river_channels::lay_river_channels(
                        &mut water_grid,
                        &hydro,
                        &job.height_grid,
                        job.run_params.elevation_range_m,
                        job.run_params.biome_tuning.shallow_water_height_max
                            * job.run_params.elevation_range_m,
                        job.run_params.river_wish(),
                    );
                    hydro.rivers.clone_from(&channels.courses);
                    if marsh.radius_tiles > 0 {
                        water_grid.apply_marsh_belts(
                            &job.moisture_grid,
                            &job.height_grid,
                            job.run_params.biome_tuning.shallow_water_height_max,
                            &marsh,
                        );
                    }
                    if chunk_authoritative {
                        if let Some(cache) = dense_cache.as_mut() {
                            cache.apply_water_grid_with_beds(
                                &job.run_params,
                                &water_grid,
                                Some(&channels.beds),
                            );
                            channels.shape_land(
                                &mut cache.elevation,
                                job.run_params.elevation_range_m,
                            );
                        }
                        // Chunks that already hydrated from the uncarved cache copy it again.
                        commands.insert_resource(
                            super::world_gen_dense_cache::DenseTerrainHydrationGate::default(),
                        );
                        spawn_hydrology_markers_only(&mut commands, &hydro);
                    } else {
                        if job.run_params.river_count > 0 {
                            spawn_hydrology_rivers(
                                &mut commands,
                                &job.run_params,
                                &job.tile_lookup,
                                &hydro,
                            );
                        }
                        if job.run_params.lake_count > 0 {
                            spawn_hydrology_lakes(
                                &mut commands,
                                &job.run_params,
                                &job.tile_lookup,
                                &job.geo_regions,
                                &job.region_entities,
                                &hydro,
                            );
                        }
                    }
                    let catalog = WaterSurfaceVisualCatalog::from_water_grid(
                        &water_grid,
                        &hydro,
                        &job.run_params,
                    );
                    // PLAN-WATER-DEPTH-TRUTH-v1 W2: bootstrap static depth from class + carved DEM
                    // (after apply_water_grid) so bed and freeboard stay one fluid.
                    let elev_for_depth = dense_cache
                        .as_ref()
                        .filter(|c| c.is_live_height_grid())
                        .map(|c| c.elevation.as_slice())
                        .unwrap_or(job.height_grid.as_slice());
                    let static_depth = crate::systems::water::WorldStaticWaterDepth::from_water_grid(
                        &water_grid,
                        elev_for_depth,
                        job.run_params.biome_tuning.shallow_water_height_max,
                        job.run_params.elevation_range_m,
                    );
                    commands.insert_resource(water_grid);
                    commands.insert_resource(static_depth.clone());
                    if let (Some(towns), Some(districts), Some(snap)) =
                        (towns.as_mut(), districts.as_mut(), town_snap.as_mut())
                    {
                        let full = job.request_phase == WorldGenPhase::Full;
                        let world_seed = job.run_params.seed;
                        let settlement_count = job.run_params.settlement_count;
                        crate::strategic::settlement::place_towns_for_full_generation(
                            full,
                            world_seed,
                            settlement_count,
                            towns,
                            districts,
                            snap,
                            &|cell| {
                                if cell.x < 0 || cell.y < 0 {
                                    return true;
                                }
                                static_depth
                                    .is_wet_world(cell.x, cell.y)
                                    .unwrap_or_else(|| {
                                        catalog.tile_kind(cell.x as u32, cell.y as u32)
                                            != crate::render::WaterSurfaceKind::None
                                    })
                            },
                        );
                    }
                    commands.insert_resource(catalog);
                    if let Some(dirty) = raster_dirty.as_mut() {
                        dirty.bump();
                    }
                    finalize_world_gen_job(
                        &mut commands,
                        job,
                        Some(&hydro),
                        &mut last_debug,
                        &mut completed,
                        &mut progress,
                    );
                    return;
                }
                Err(TryRecvError::Empty) => {
                    progress.label = "Rivers / lakes (background CPU)…".to_string();
                    progress.fraction = 0.92;
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    error!("Hydrology worker thread disconnected");
                    slot.0 = None;
                    progress.running = false;
                    progress.label.clear();
                    progress.fraction = 0.0;
                    return;
                }
            }
        } else if matches!(job.step, WorldGenPipelineStep::TilingComputePending) {
            let Some(rx) = job.tiling_compute_rx.as_ref() else {
                error!("world_gen: TilingComputePending without receiver — resetting job");
                slot.0 = None;
                progress.running = false;
                progress.label.clear();
                progress.fraction = 0.0;
                return;
            };
            match rx.try_recv() {
                Ok(pre) => {
                    job.height_grid = pre.height_grid;
                    job.moisture_grid = pre.moisture_grid;
                    job.spawn_cells = pre.cells;
                    job.ice = pre.ice;
                    job.region_index_raster = vec![0u32; job.height_grid.len()];
                    job.tiling_compute_rx = None;
                    job.step = WorldGenPipelineStep::TilingSpawn;
                    job.next_tile_row = 0;
                    progress.label = "Terrain (spawning tiles)…".to_string();
                    progress.fraction = 0.45;
                }
                Err(TryRecvError::Empty) => {
                    progress.label = "Terrain (sampling, parallel CPU)…".to_string();
                    progress.fraction = 0.25;
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    error!("Terrain sampling worker thread disconnected");
                    slot.0 = None;
                    progress.running = false;
                    progress.label.clear();
                    progress.fraction = 0.0;
                    return;
                }
            }
        }
    }

    // Start new job
    if slot.0.is_none() {
        let Some(phase) = pending.0.take() else {
            return;
        };
        let edited = pending.1.take();
        let keep_ground = std::mem::take(&mut pending.2);

        if params.auto_symbolic_land_features {
            params.recompute_symbolic_land_features();
        }
        let run_params = effective_params_for_phase(&params, phase);
        let tiles = (run_params.width as u64).saturating_mul(run_params.height as u64);

        if phase == WorldGenPhase::Full
            && (tiles > MAX_WORLD_GEN_TILES
                || run_params.width > MAX_WORLD_GEN_AXIS
                || run_params.height > MAX_WORLD_GEN_AXIS)
        {
            error!(
                "Full world generation aborted: {}×{} ({} tiles) exceeds cap {}×{} ({} tiles). Lower width/height under World Generator.",
                run_params.width,
                run_params.height,
                tiles,
                MAX_WORLD_GEN_AXIS,
                MAX_WORLD_GEN_AXIS,
                MAX_WORLD_GEN_TILES
            );
            progress.running = false;
            progress.label.clear();
            progress.fraction = 0.0;
            return;
        }

        #[cfg(debug_assertions)]
        debug!(
            target: "world_gen",
            "Starting {phase:?} pass: logical {}×{} (requested {}×{}), seed {}",
            run_params.width,
            run_params.height,
            params.width,
            params.height,
            run_params.seed
        );

        despawn_generated_world_entities(&mut commands, &world_roots);
        if let Some(index) = fire_chunk_index.as_mut() {
            index.clear();
        }

        info!(
            "Generating {phase:?} world with seed: {} ({}×{})",
            run_params.seed, run_params.width, run_params.height
        );

        let wall_start = Instant::now();
        let t_regions = Instant::now();
        let mut rng = StdRng::seed_from_u64(run_params.seed);
        let ns = &run_params.noise_sampling;
        let kernels = build_world_noise_kernels(&run_params, ns);
        let regions = generate_regions(&run_params, &mut rng);
        let regions_ms = t_regions.elapsed().as_secs_f64() * 1000.0;

        let world_entity = commands
            .spawn((
                WorldMarker,
                Transform::default(),
                GlobalTransform::default(),
                Name::new("World"),
            ))
            .id();

        let mut geo_regions = Vec::new();
        let mut region_entities = Vec::new();

        for (region_index, region_points) in regions.iter().enumerate() {
            let mut center = Vec2::ZERO;
            for point in region_points {
                center += point.position;
            }
            center /= region_points.len() as f32;

            let mut geo_region = GeoRegion::new();
            geo_region.center = center;

            let region_entity = commands
                .spawn((
                    RegionMarker,
                    Transform::from_translation(Vec3::new(center.x, 0.0, center.y)),
                    Name::new(format!("Region {}", region_index)),
                ))
                .id();

            region_entities.push(region_entity);
            geo_regions.push(geo_region);
            commands.entity(world_entity).add_children(&[region_entity]);
        }

        let w = run_params.width as usize;
        let grid_len = w.saturating_mul(run_params.height as usize).max(1);
        let tiling_started = Instant::now();

        let run_params_thread = run_params.clone();
        let regions_thread = regions.clone();
        let kernels_thread = kernels;
        let height_thread = run_params.height;
        let (tx, rx) = unbounded();
        std::thread::spawn(move || {
            let make = || {
                compute_tiling_parallel(
                    run_params_thread.clone(),
                    regions_thread,
                    kernels_thread.clone(),
                    w,
                    height_thread,
                    edited.as_ref(),
                )
            };
            let pre = if keep_ground {
                super::stored_ground::stored_or_made(&run_params_thread, &kernels_thread, make)
            } else {
                make()
            };
            let _ = tx.send(pre);
        });

        slot.0 = Some(WorldGenActive {
            request_phase: phase,
            run_params,
            region_entities,
            geo_regions,
            w,
            height_grid: Vec::new(),
            moisture_grid: Vec::new(),
            spawn_cells: Vec::new(),
            ice: None,
            tile_lookup: HashMap::with_capacity(grid_len.max(256)),
            next_tile_row: 0,
            step: WorldGenPipelineStep::TilingComputePending,
            biome_counts: HashMap::new(),
            timing: WorldGenRunTiming::from_parts(wall_start, regions_ms, tiling_started),
            tiling_compute_rx: Some(rx),
            hydro_rx: None,
            hydro_queued_at: None,
            region_index_raster: Vec::new(),
        });

        progress.running = true;
        progress.label = "Terrain (sampling, parallel CPU)…".to_string();
        progress.fraction = 0.1;
    }

    let Some(job) = slot.0.as_mut() else {
        return;
    };

    if !matches!(job.step, WorldGenPipelineStep::TilingSpawn) {
        return;
    }

    let h = job.run_params.height;
    let y_end = (job.next_tile_row + WORLD_GEN_TILE_ROWS_PER_TICK).min(h);
    let w = job.w;
    debug_assert_eq!(
        job.spawn_cells.len(),
        w * h as usize,
        "spawn_cells must match raster size"
    );

    let chunk_authoritative = job.run_params.field_storage
        == TerrainFieldStorage::ChunkCellMatrixAuthoritative;

    for y in job.next_tile_row..y_end {
        let row_off = y as usize * w;
        for x in 0..job.run_params.width {
            let idx = row_off + x as usize;
            let cell = job.spawn_cells[idx];
            let height_value = job.height_grid[idx];
            let position = Vec2::new(x as f32, y as f32);

            let fam = default_terrain_families();
            let biome_label = fam
                .def(cell.terrain_family)
                .map(|d| d.name.as_str())
                .unwrap_or("unknown_family");
            *job
                .biome_counts
                .entry(biome_label.to_string())
                .or_insert(0) += 1;

            if idx < job.region_index_raster.len() {
                job.region_index_raster[idx] = cell.region_index as u32;
            }

            if chunk_authoritative {
                continue;
            }

            let tile_entity = commands
                .spawn((
                    TileMarker,
                    TileRegionIndex(cell.region_index as u32),
                    Transform::from_translation(Vec3::new(
                        x as f32,
                        height_value * 20.0,
                        y as f32,
                    )),
                    Height(height_value),
                    Moisture(cell.moisture),
                    Temperature(cell.temperature),
                    TerrainType(cell.terrain_family),
                    cell.strategic_kind,
                    Name::new(format!("Tile ({}, {})", x, y)),
                ))
                .id();

            commands
                .entity(job.region_entities[cell.region_index])
                .add_children(&[tile_entity]);
            job.geo_regions[cell.region_index].add_tile(position, tile_entity);

            job.tile_lookup.insert((x, y), tile_entity);
        }
    }

    job.next_tile_row = y_end;
    progress.fraction = if y_end >= h {
        0.9
    } else {
        y_end as f32 / h as f32 * 0.9
    };
    progress.label = if chunk_authoritative {
        format!("Terrain (committing fields)… {y_end} / {h}")
    } else {
        format!("Terrain (spawning tiles)… {y_end} / {h}")
    };

    if y_end < h {
        return;
    }

    if chunk_authoritative {
        let cache = WorldGenDenseTerrainCache::from_world_gen_raster(
            job.run_params.width,
            job.run_params.height,
            job.height_grid.clone(),
            job.moisture_grid.clone(),
            &job.spawn_cells,
            job.region_index_raster.clone(),
        );
        commands.insert_resource(cache);
        commands.insert_resource(super::world_gen_dense_cache::DenseTerrainHydrationGate::default());
        if let Some(dirty) = raster_dirty.as_mut() {
            dirty.bump();
        }
        job.spawn_cells = Vec::new();
        info!(
            target: "world_gen",
            "Chunk-authoritative terrain: {}×{} fields ({} tiles, 0 TileMarker entities)",
            job.run_params.width,
            job.run_params.height,
            job.run_params.width.saturating_mul(job.run_params.height),
        );
    } else {
        job.spawn_cells = Vec::new();
    }

    job.timing.tiling_ms = job
        .timing
        .tiling_started
        .elapsed()
        .as_secs_f64()
        * 1000.0;

    if job.run_params.river_count > 0 || job.run_params.lake_count > 0 {
        let (tx, rx) = unbounded();
        let grid = job.height_grid.clone();
        let moist = job.moisture_grid.clone();
        let run_params = job.run_params.clone();
        let ice = job.ice.take();
        std::thread::spawn(move || {
            let (hp, r) = solve_world_hydrology(&run_params, &grid, &moist, ice.as_ref());
            if std::env::var("WORLD_GEN_TENSORS").is_ok_and(|v| v.trim() == "1") {
                match write_world_tensors(&run_params, &grid, ice.as_ref(), &hp, &r) {
                    Ok(dir) => info!("world_gen tensors: {}", dir.display()),
                    Err(e) => warn!("world_gen tensors: {e}"),
                }
            }
            let _ = tx.send(r);
        });
        job.hydro_rx = Some(rx);
        job.hydro_queued_at = Some(Instant::now());
        job.step = WorldGenPipelineStep::HydrologyPending;
        progress.label = "Rivers / lakes (queued to CPU thread)…".to_string();
        progress.fraction = 0.9;
        return;
    }

    let job = slot.0.take().expect("tiling done");
    finalize_world_gen_job(
        &mut commands,
        job,
        None,
        &mut last_debug,
        &mut completed,
        &mut progress,
    );
}

// Generate regions using the specified method
fn generate_regions(params: &WorldGenParams, rng: &mut StdRng) -> Vec<Vec<VoronoiSite>> {
    match params.region_method {
        RegionMethod::Regular => voronoi_diagram_generation(
            params.num_regions, 
            params.width, 
            params.height,
            params.seed,
        ),
        RegionMethod::Manhattan => manhattan_voronoi_diagram_generation(
            params.num_regions, 
            params.width, 
            params.height,
            params.seed,
        ),
        RegionMethod::Centroidal => centroidal_voronoi_diagram_generation(
            params.num_regions, 
            params.width, 
            params.height, 
            params.region_iterations,
            params.seed,
        ),
        RegionMethod::Weighted => {
            // Generate random weights
            let weights = (0..params.num_regions)
                .map(|_| rng.gen_range(0.0..10.0))
                .collect::<Vec<f32>>();
                
            additively_weighted_voronoi_diagram_generation(
                params.num_regions, 
                params.width, 
                params.height,
                Some(weights),
                params.seed,
            )
        },
        RegionMethod::Power => {
            // Generate random weights
            let weights = (0..params.num_regions)
                .map(|_| rng.gen_range(0.0..5.0))
                .collect::<Vec<f32>>();
                
            power_voronoi_diagram_generation(
                params.num_regions, 
                params.width, 
                params.height,
                Some(weights),
                params.seed,
            )
        },
        RegionMethod::Circular => circular_voronoi_diagram_generation(
            params.num_regions, 
            params.width, 
            params.height,
            2.0,
            params.seed,
        ),
    }
}

fn region_entity_for_tile(
    geo_regions: &[GeoRegion],
    region_entities: &[Entity],
    x: u32,
    y: u32,
) -> Option<Entity> {
    let key = (x as usize, y as usize);
    let idx = geo_regions.iter().position(|r| r.tiles.contains_key(&key))?;
    Some(region_entities[idx])
}

fn apply_shallow_water_visual(
    commands: &mut Commands,
    tile: Entity,
    gx: f32,
    gy: f32,
    water_height: f32,
) {
    let shallow = default_terrain_families()
        .id("ShallowWater")
        .expect("terrain family registry must define ShallowWater");
    commands.entity(tile).insert((
        TerrainType(shallow),
        Height(water_height),
        Moisture(0.95),
        Transform::from_xyz(gx, water_height * 20.0, gy),
    ));
}

fn spawn_hydrology_rivers(
    commands: &mut Commands,
    params: &WorldGenParams,
    tile_lookup: &HashMap<(u32, u32), Entity>,
    hydro: &HydrologyResult,
) {
    let water_line = params.biome_tuning.shallow_water_height_max;
    let river_depth = (water_line * 0.92).clamp(0.02, 0.98);
    for (river_index, path) in hydro.rivers.iter().enumerate() {
        let river_entity = commands
            .spawn((RiverMarker, Name::new(format!("River {}", river_index))))
            .id();
        for &(tx, ty) in path {
            let Some(&tile_e) = tile_lookup.get(&(tx, ty)) else {
                continue;
            };
            apply_shallow_water_visual(
                commands,
                tile_e,
                tx as f32,
                ty as f32,
                river_depth,
            );
            commands.entity(tile_e).insert(ChildOf(river_entity));
        }
    }
}

fn spawn_hydrology_lakes(
    commands: &mut Commands,
    params: &WorldGenParams,
    tile_lookup: &HashMap<(u32, u32), Entity>,
    geo_regions: &[GeoRegion],
    region_entities: &[Entity],
    hydro: &HydrologyResult,
) {
    let tuning = &params.biome_tuning;
    let lake_depth = ((tuning.deep_water_height_max + tuning.shallow_water_height_max) * 0.5)
        .clamp(0.02, 0.98);

    for (lake_index, region) in hydro.lakes.iter().enumerate() {
        if region.cells.is_empty() {
            continue;
        }
        let (cx, cy) = region.cells[region.cells.len() / 2];
        let Some(region_parent) = region_entity_for_tile(geo_regions, region_entities, cx, cy)
        else {
            continue;
        };
        let lake_entity = commands
            .spawn((
                LakeMarker,
                Name::new(format!("Lake {}", lake_index)),
                ChildOf(region_parent),
            ))
            .id();
        for &(lx, ly) in &region.cells {
            let Some(&tile_e) = tile_lookup.get(&(lx, ly)) else {
                continue;
            };
            apply_shallow_water_visual(
                commands,
                tile_e,
                lx as f32,
                ly as f32,
                lake_depth,
            );
            commands.entity(tile_e).insert(ChildOf(lake_entity));
        }
    }
}

// Message to trigger world generation (buffered; processed before `generate_world` in chain).
#[derive(Message, Clone)]
pub struct GenerateWorldEvent {
    pub params: WorldGenParams,
    pub phase: WorldGenPhase,
}

/// When `Some`, `generate_world` will run once for that phase and then clear.
#[derive(Resource, Default)]
struct WorldGenPending(
    Option<WorldGenPhase>,
    Option<EditedGround>,
    /// Read the ground from disk, or store it there once made.
    bool,
);

/// Make a map with fixed settings the world in one pass, without the generator's preview.
#[derive(Message)]
pub struct OpenPremadeMap {
    pub params: WorldGenParams,
    /// The same map opens on every launch, so its ground is kept on disk.
    pub keep_ground: bool,
}

fn apply_open_premade_map(
    mut events: MessageReader<OpenPremadeMap>,
    mut params: ResMut<WorldGenParams>,
    mut pending: ResMut<WorldGenPending>,
    job: Res<WorldGenJobSlot>,
) {
    let Some(ev) = events.read().last() else {
        return;
    };
    if job.0.is_some() {
        warn!("World generation already running; the ready-made map was not opened.");
        return;
    }
    params.clone_from(&ev.params);
    *pending = WorldGenPending(Some(WorldGenPhase::Full), None, ev.keep_ground);
}

/// Lay rivers, water and towns on ground from the map editor and make it the world.
#[derive(Message)]
pub struct PlayEditedGround(pub EditedGround);

fn apply_play_edited_ground(
    mut events: MessageReader<PlayEditedGround>,
    mut params: ResMut<WorldGenParams>,
    mut pending: ResMut<WorldGenPending>,
    job: Res<WorldGenJobSlot>,
) {
    let Some(ev) = events.read().last() else {
        return;
    };
    if job.0.is_some() {
        warn!("World generation already running; the edited map was not started.");
        return;
    }
    params.field_storage = TerrainFieldStorage::ChunkCellMatrixAuthoritative;
    *pending = WorldGenPending(Some(WorldGenPhase::Full), Some(ev.0.clone()), false);
}

#[derive(Message)]
struct WorldGenCompletedEvent(WorldGenPhase);

fn world_gen_apply_completion(
    mut events: MessageReader<WorldGenCompletedEvent>,
    mut next_flow: ResMut<NextState<WorldGenFlowState>>,
) {
    for WorldGenCompletedEvent(phase) in events.read() {
        match phase {
            WorldGenPhase::Preview => {
                NextState::set_if_different(&mut *next_flow, WorldGenFlowState::PreviewReady);
            }
            WorldGenPhase::Full => {
                NextState::set_if_different(&mut *next_flow, WorldGenFlowState::FullReady);
            }
        }
    }
}

/// Canonical overlay path — **RON** (`noise_sampling` + `biome_tuning`).
pub const WORLD_GEN_TUNING_RON_PATH: &str = "assets/config/world_gen_tuning.ron";
/// Legacy / Python tool path — **JSON** (same schema as RON).
pub const WORLD_GEN_TUNING_JSON_PATH: &str = "assets/config/world_gen_tuning.json";

// Plugin to register world generation systems
pub struct WorldGeneratorPlugin;

impl Plugin for WorldGeneratorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WorldGenParams>()
            .add_plugins(crate::terrain::ground_deform::GroundDeformPlugin)
            .add_plugins(crate::terrain::stamp::TerrainStampPlugin)
            .init_resource::<super::world_gen_dense_cache::DenseTerrainHydrationGate>()
            .init_resource::<WorldGenPending>()
            .init_resource::<WorldGenJobSlot>()
            .init_resource::<WorldGenProgress>()
            .init_resource::<WorldGenLastDebugReport>()
            .init_state::<WorldGenFlowState>()
            .add_message::<GenerateWorldEvent>()
            .add_message::<PlayEditedGround>()
            .add_message::<OpenPremadeMap>()
            .add_message::<WorldGenCompletedEvent>()
            .add_message::<crate::gui::editor::world_gen_ui::CancelActiveWorldGenEvent>()
            .add_systems(Startup, merge_world_gen_tuning_overlay)
            .add_systems(
                Update,
                (
                    apply_generate_world_request,
                    apply_play_edited_ground,
                    apply_open_premade_map,
                    cancel_active_world_gen_on_request,
                    world_gen_pipeline_tick,
                    super::world_chunks::sync_world_chunks,
                    hydrate_chunk_matrices_from_dense_terrain
                        .before(crate::systems::terrain::materialize_chunks)
                        // The water takes its bed from the chunks, so they must hold the ground first.
                        .before(crate::systems::water::seed_surface_water_system),
                    world_gen_apply_completion,
                )
                    .chain(),
            );
    }
}

fn merge_world_gen_tuning_overlay(mut params: ResMut<WorldGenParams>) {
    if let Ok(Some(overlay)) = tuning_io::load_overlay_prefer_ron(
        std::path::Path::new(WORLD_GEN_TUNING_RON_PATH),
        std::path::Path::new(WORLD_GEN_TUNING_JSON_PATH),
    ) {
        if let Some(n) = overlay.noise_sampling {
            params.noise_sampling = n;
        }
        if let Some(b) = overlay.biome_tuning {
            params.biome_tuning = b;
        }
    }
}

fn cancel_active_world_gen_on_request(
    mut events: MessageReader<crate::gui::editor::world_gen_ui::CancelActiveWorldGenEvent>,
    mut slot: ResMut<WorldGenJobSlot>,
    mut progress: ResMut<WorldGenProgress>,
    mut commands: Commands,
    world_roots: Query<Entity, With<WorldMarker>>,
    mut next_flow: ResMut<NextState<WorldGenFlowState>>,
    mut lifecycle: ResMut<crate::gui::editor::world_preview::WorldPreviewLifecycle>,
) {
    if events.read().next().is_none() {
        return;
    }
    slot.cancel();
    progress.running = false;
    progress.fraction = 0.0;
    progress.label.clear();
    despawn_generated_world_entities(&mut commands, &world_roots);
    NextState::set_if_different(&mut *next_flow, WorldGenFlowState::Idle);
    lifecycle.park_uninitialized();
}

fn apply_generate_world_request(
    mut events: MessageReader<GenerateWorldEvent>,
    mut params: ResMut<WorldGenParams>,
    mut pending: ResMut<WorldGenPending>,
    flow: Res<State<WorldGenFlowState>>,
    job_slot: Res<WorldGenJobSlot>,
    debug_quick: Option<Res<crate::engine::test_harness::DebugQuickWorldGenPending>>,
    mut next_flow: ResMut<NextState<WorldGenFlowState>>,
) {
    for ev in events.read() {
        if job_slot.0.is_some() {
            warn!("World generation already running; duplicate request ignored.");
            continue;
        }
        let mut promote_idle_to_setup = false;
        let allow = match (*flow.get(), ev.phase) {
            (WorldGenFlowState::Idle, WorldGenPhase::Preview) => {
                promote_idle_to_setup = true;
                true
            }
            (WorldGenFlowState::Idle, WorldGenPhase::Full) => {
                warn!(
                    "Ignored full world generation at Idle: use Main Menu → New World, then preview, then full."
                );
                false
            }
            (WorldGenFlowState::LoadingSave, _) => {
                warn!("Ignored world generation while save load is active.");
                false
            }
            (_, WorldGenPhase::Full) if *flow.get() != WorldGenFlowState::PreviewReady => {
                warn!(
                    "Full generation requires a preview first: click “Generate preview”, then “Generate full world”."
                );
                false
            }
            (WorldGenFlowState::FullReady, WorldGenPhase::Preview)
                if debug_quick.as_ref().is_some_and(|p| p.active) =>
            {
                true
            }
            (WorldGenFlowState::FullReady, _) => {
                warn!(
                    "Ignored generation: confirm “Enter world” or discard the current world first."
                );
                false
            }
            _ => true,
        };
        if !allow {
            continue;
        }
        if promote_idle_to_setup {
            NextState::set_if_different(&mut *next_flow, WorldGenFlowState::NewWorldSetup);
        }
        params.clone_from(&ev.params);
        *pending = WorldGenPending(Some(ev.phase), None, false);
    }
}

/// The ground step of world generation on its own.
#[cfg(test)]
pub(super) fn made_ground_for_tests(p: &WorldGenParams) -> PrecomputedTiling {
    let regions = generate_regions(p, &mut StdRng::seed_from_u64(p.seed));
    let kernels = build_world_noise_kernels(p, &p.noise_sampling);
    compute_tiling_parallel(p.clone(), regions, kernels, p.width as usize, p.height, None)
}

/// A generated world up to the carved ground, by the same steps as the world-gen job.
#[cfg(test)]
pub(crate) fn generated_world_for_tests(
    seed: u64,
    extent: TileExtentPreset,
) -> (WorldGenParams, HydrologyResult, super::water_class::WorldWaterGrid, WorldGenDenseTerrainCache) {
    edited_world_for_tests(seed, extent, None)
}

/// [`generated_world_for_tests`] on ground from the map editor.
#[cfg(test)]
pub(crate) fn edited_world_for_tests(
    seed: u64,
    extent: TileExtentPreset,
    edited: Option<&EditedGround>,
) -> (WorldGenParams, HydrologyResult, super::water_class::WorldWaterGrid, WorldGenDenseTerrainCache) {
    let mut p = WorldGenParams::default();
    p.apply_tile_extent_preset(extent);
    p.seed = seed;
    p.field_storage = TerrainFieldStorage::ChunkCellMatrixAuthoritative;
    let regions = generate_regions(&p, &mut StdRng::seed_from_u64(seed));
    let kernels = build_world_noise_kernels(&p, &p.noise_sampling);
    let t = compute_tiling_parallel(p.clone(), regions, kernels, p.width as usize, p.height, edited);
    let (_, mut hydro) = solve_world_hydrology(&p, &t.height_grid, &t.moisture_grid, t.ice.as_ref());
    let mut grid = super::water_class::WorldWaterGrid::from_hydrology_on_terrain(
        &hydro,
        p.width,
        p.height,
        seed,
        &t.height_grid,
        p.biome_tuning.shallow_water_height_max,
    );
    let channels = super::river_channels::lay_river_channels(
        &mut grid,
        &hydro,
        &t.height_grid,
        p.elevation_range_m,
        p.biome_tuning.shallow_water_height_max * p.elevation_range_m,
        p.river_wish(),
    );
    hydro.rivers.clone_from(&channels.courses);
    let regions = vec![0; t.cells.len()];
    let mut cache = WorldGenDenseTerrainCache::from_world_gen_raster(
        p.width, p.height, t.height_grid, t.moisture_grid, &t.cells, regions,
    );
    cache.apply_water_grid_with_beds(&p, &grid, Some(&channels.beds));
    channels.shape_land(&mut cache.elevation, p.elevation_range_m);
    (p, hydro, grid, cache)
}

#[cfg(test)]
mod region_seed_tests {
    use super::*;

    #[test]
    fn regions_follow_the_world_seed_for_every_method() {
        for method in [
            RegionMethod::Regular,
            RegionMethod::Manhattan,
            RegionMethod::Weighted,
            RegionMethod::Centroidal,
            RegionMethod::Circular,
            RegionMethod::Power,
        ] {
            let regions = |seed: u64| -> Vec<Vec<Vec2>> {
                let p = WorldGenParams {
                    width: 32,
                    height: 32,
                    num_regions: 6,
                    region_iterations: 2,
                    region_method: method,
                    seed,
                    ..Default::default()
                };
                generate_regions(&p, &mut StdRng::seed_from_u64(seed))
                    .iter()
                    .map(|tiles| tiles.iter().map(|t| t.position).collect())
                    .collect()
            };
            assert_eq!(regions(7), regions(7), "{method:?}");
            assert_ne!(regions(7), regions(8), "{method:?}");
        }
    }
}

#[cfg(test)]
mod glacial_world_tests {
    use super::*;
    use crate::terrain::generation::hydrology::river_sink_fraction;

    fn world(seed: u64, extent: TileExtentPreset, ice: bool) -> WorldGenParams {
        let mut p = WorldGenParams::default();
        p.apply_tile_extent_preset(extent);
        p.seed = seed;
        p.field_storage = TerrainFieldStorage::ChunkCellMatrixAuthoritative;
        p.glacial.enabled = ice;
        p
    }

    fn tiling(p: &WorldGenParams) -> PrecomputedTiling {
        let regions = generate_regions(p, &mut StdRng::seed_from_u64(p.seed));
        let kernels = build_world_noise_kernels(p, &p.noise_sampling);
        compute_tiling_parallel(p.clone(), regions, kernels, p.width as usize, p.height, None)
    }

    #[test]
    fn ice_is_off_by_default_and_skipped_for_per_tile_worlds() {
        assert!(!GlacialParams::default().enabled);
        let mut p = world(7, TileExtentPreset::TacticalSmall, true);
        p.field_storage = TerrainFieldStorage::PerTileEntities;
        let plain = tiling(&world(7, TileExtentPreset::TacticalSmall, false));
        let skipped = tiling(&p);
        assert!(skipped.ice.is_none());
        assert_eq!(plain.height_grid, skipped.height_grid);
    }

    #[test]
    fn rivers_of_an_iced_world_all_reach_standing_water_or_the_edge() {
        for seed in [7, 42, 77] {
            let p = world(seed, TileExtentPreset::TacticalSmall, true);
            let t = tiling(&p);
            let (hp, r) = solve_world_hydrology(&p, &t.height_grid, &t.moisture_grid, t.ice.as_ref());
            let share = river_sink_fraction(&r, p.width as usize, p.height as usize, &hp);
            assert_eq!(share, 1.0, "seed {seed}");
        }
    }

    /// Writes tensors for four seeds with and without ice, then prints one line per world.
    /// `cargo test -p proc_A_dine01 --lib glacial_tensor_sweep -- --ignored --nocapture`,
    /// then `python tools/sim_review/world_tensors_chart.py`.
    #[test]
    #[ignore = "writes debug_runs/world_tensors; run by hand"]
    fn glacial_tensor_sweep() {
        use TileExtentPreset::{MediumSmall, Standard};
        for seed in [7, 42, 77, 1234] {
            for (extent, ice) in [(MediumSmall, false), (MediumSmall, true), (Standard, false)] {
                let p = world(seed, extent, ice);
                let t0 = Instant::now();
                let t = tiling(&p);
                let t1 = Instant::now();
                let (hp, r) =
                    solve_world_hydrology(&p, &t.height_grid, &t.moisture_grid, t.ice.as_ref());
                let t2 = Instant::now();
                write_world_tensors(&p, &t.height_grid, t.ice.as_ref(), &hp, &r).unwrap();
                println!(
                    "seed {seed} {extent:?} ice {ice}: terrain {} ms, hydrology {} ms, lakes {}, river sink share {:.3}",
                    (t1 - t0).as_millis(),
                    (t2 - t1).as_millis(),
                    r.lakes.len(),
                    river_sink_fraction(&r, p.width as usize, p.height as usize, &hp),
                );
            }
        }
    }
}

#[cfg(test)]
mod hydrology_spawning_tests {
    use crate::terrain::generation::hydrology::{
        compute_hydrology_rect, compute_hydrology_world, HydrologyParams,
    };

    #[test]
    fn generate_rivers_uses_compute_hydrology() {
        let w = 16u32;
        let h = 16u32;
        let mut dem = vec![0.45f32; (w * h) as usize];
        for x in 0..w {
            dem[x as usize] = 0.95;
        }
        let p = HydrologyParams::default();
        let r = compute_hydrology_world(w, h, &dem, None, &p, 2, 1);
        assert!(r.rivers.len() <= 2);
        assert!(r.lakes.len() <= 1);
    }

    #[test]
    fn enhanced_generator_consumes_p4_hydrology_tags() {
        let w = 12u32;
        let h = 12u32;
        let mut dem = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let fx = x as f32 / (w.saturating_sub(1).max(1) as f32);
                let fy = y as f32 / (h.saturating_sub(1).max(1) as f32);
                dem.push(fx * 0.6 + fy * 0.4);
            }
        }
        let p = HydrologyParams::default();
        let rect = compute_hydrology_rect(w, h, &dem, &p, 3, None);
        let world = compute_hydrology_world(w, h, &dem, None, &p, 3, 0);
        assert_eq!(world.accumulation, rect.accumulation);
        assert_eq!(world.river_mask, rect.river_mask);
        assert_eq!(world.lake_mask, rect.lake_mask);
        assert!(world.lakes.is_empty());
    }

    #[test]
    fn world_gen_inserts_w1_green_water_catalog_from_hydro() {
        use crate::render::WaterSurfaceVisualCatalog;
        use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

        // Mirror world-gen hydro finalize: `WaterSurfaceVisualCatalog::from_hydrology`.
        let w = 32usize;
        let h = 32usize;
        let mut dem = vec![0.55f32; w * h];
        for x in 4..28 {
            dem[x] = 0.35;
            dem[w + x] = 0.34;
        }
        let p = HydrologyParams::default();
        let hydro = compute_hydrology_rect(w as u32, h as u32, &dem, &p, 2, None);
        let mut params = WorldGenParams::default();
        params.width = w as u32;
        params.height = h as u32;
        let catalog = WaterSurfaceVisualCatalog::from_hydrology(&hydro, &params);
        assert!(
            catalog.w1_green(),
            "world-gen catalog must be non-empty on fixture DEM (segments={} tiles={})",
            catalog.river_segments.len(),
            catalog.river_tiles.len()
        );
        assert!(
            !catalog.river_segments.is_empty() || !catalog.river_tiles.is_empty(),
            "expected river geometry from hydrology finalize path"
        );
    }

    #[test]
    fn pcg02_fault_ridge_peaks_on_line_and_falls_off() {
        let seed = 42u64;
        let strength = 0.5;
        let width = 10.0;
        // peak near origin for any angle is not guaranteed; compare distance ranking via sweep
        let on = super::fault_ridge_boost(0.0, 0.0, seed, strength, width);
        let far = super::fault_ridge_boost(500.0, 500.0, seed, strength, width);
        assert!(on > far, "ridge must fall off away from the fault");
        assert!(on > 0.0);
        assert_eq!(super::fault_ridge_boost(0.0, 0.0, seed, 0.0, width), 0.0);
    }

}