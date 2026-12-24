//! Meso-scale **vegetation structure** — continuous fields between terrain tags and individual trees.
//!
//! CPU-authoritative scalars per chunk (subcell SoA is a future step). Drives fire fuel synthesis,
//! preview tinting, logistics concealment hooks, and succession-ish recovery after disturbance.

use bevy::prelude::*;

use super::ChunkEcology;
use crate::systems::chunk_sim_lod::ChunkSimLod;
use crate::systems::weather::ChunkWeather;
use crate::terrain::biome::BiomeWeights;
use crate::terrain::generation::{landform_means, Chunk, ChunkCellMatrix};

/// High-level vegetation community — derived from structure fields + climate, **not** a terrain family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VegetationStructure {
    Grass,
    Shrubland,
    SparseForest,
    MixedForest,
    DenseForest,
    OldGrowth,
    SwampForest,
    BurnScar,
    Regrowth,
}

/// Post-disturbance recovery stage for economy / recon / GPU growth passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EcologicalSuccessionStage {
    Bare,
    Grass,
    Shrub,
    YoungForest,
    MatureForest,
    OldGrowth,
}

/// Ordering of the canopy single-writer pipeline (VEG-C07).
///
/// `Inputs` systems only fill [`CanopyDrivers`]; `Apply` ([`vegetation_field_tick`]) is the one
/// system that writes `VegetationField::canopy_density`.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum VegetationCanopySet {
    Inputs,
    Apply,
}

/// Canopy cover left after a clear or harvest, before regrowth.
pub const CANOPY_CLEARED_DENSITY: f32 = 0.05;

/// Inputs to the canopy writer. Other systems set these; only [`vegetation_field_tick`] reads them
/// and writes `canopy_density`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct CanopyDrivers {
    /// Graph-derived target density for chunks with a landscape program. Replaces the biomass target.
    pub population_density: Option<f32>,
    /// Succession floor: the canopy target never drops below this.
    pub succession_floor: f32,
    /// Succession-derived `old_growth` value. Applied directly by the tick (the one writer);
    /// `None` leaves the biomass-driven smoothing.
    pub old_growth_target: Option<f32>,
    /// One-shot clear (construction, harvest): caps canopy at this value, then is consumed.
    pub clear_to: Option<f32>,
    /// One-shot start: a stand that exists at world start (mature) begins at this canopy instead
    /// of growing into it from zero; capped by the biome ceiling, then consumed (CLOSE-T4).
    pub seed_to: Option<f32>,
    /// Biome ceiling: canopy, understory, old growth and fuel never exceed it (0 = nothing grows).
    /// Set from terrain suitability; 1 means unrestricted.
    pub suitability_cap: f32,
    /// Biome growth rate multiplier on the canopy and understory smoothing step.
    pub growth_scale: f32,
    /// Share of the chunk's canopy fuel that fire consumed (cells burnt out, regrowing). Fire's only way
    /// to remove canopy: it lowers the ceiling, and the canopy follows it down and, as the stand
    /// regrows, back up. Set by the per-cell stand tick.
    pub burn_canopy_loss: f32,
    /// Share of the chunk's surface fuel (understory, litter) fire consumed. A ground fire sets this
    /// without touching `burn_canopy_loss`.
    pub burn_ground_loss: f32,
    /// The world-start cover was applied. The per-cell stand is rated again then, so the first trees
    /// drawn are the grown ones.
    pub settled: bool,
}

impl Default for CanopyDrivers {
    fn default() -> Self {
        Self {
            population_density: None,
            succession_floor: 0.0,
            old_growth_target: None,
            clear_to: None,
            seed_to: None,
            settled: false,
            suitability_cap: 1.0,
            growth_scale: 1.0,
            burn_canopy_loss: 0.0,
            burn_ground_loss: 0.0,
        }
    }
}

#[derive(Component, Clone, Copy, Debug)]
#[require(CanopyDrivers)]
pub struct VegetationField {
    pub canopy_density: f32,
    pub understory_density: f32,
    pub ground_fuel: f32,
    pub dryness: f32,
    pub fuel_load: f32,
    pub old_growth: f32,
    pub fragmentation: f32,
    pub smoke_absorption: f32,
    pub concealment: f32,
    pub burn_severity: f32,
    pub regrowth_stage: f32,
}

impl Default for VegetationField {
    fn default() -> Self {
        Self {
            canopy_density: 0.28,
            understory_density: 0.22,
            ground_fuel: 0.25,
            dryness: 0.35,
            fuel_load: 0.3,
            old_growth: 0.12,
            fragmentation: 0.4,
            smoke_absorption: 0.18,
            concealment: 0.2,
            burn_severity: 0.0,
            regrowth_stage: 0.45,
        }
    }
}

/// Steep ground and ridge-heavy chunks hold less canopy. Hollows (positive curvature) hold more.
///
/// Chunk-mean signed curvature cancels on a closed bowl, so cover uses the hollow mass and the
/// ridge mass separately, plus mean slope.
fn landform_cover_scale(matrix: &ChunkCellMatrix) -> f32 {
    let (slope, _curve) = landform_means(matrix);
    let curve = crate::terrain::generation::compute_profile_curvature(matrix);
    let n = curve.len();
    if n == 0 {
        return 1.0;
    }
    let inv = 1.0 / n as f32;
    let hollow = curve.iter().map(|c| c.max(0.0)).sum::<f32>() * inv;
    let ridge = curve.iter().map(|c| (-c).max(0.0)).sum::<f32>() * inv;
    let steep = (slope / 0.2).clamp(0.0, 1.0);
    (1.0 - steep * 0.5 - (ridge / 0.04).clamp(0.0, 1.0) * 0.12
        + (hollow / 0.04).clamp(0.0, 1.0) * 0.12)
        .clamp(0.4, 1.2)
}

/// Player-visible cover for one cell. Chunk canopy times the landform scale.
#[must_use]
pub fn veg_draw_density(chunk_canopy: f32, cell_scale: f32) -> f32 {
    veg_draw_density_after_impact(chunk_canopy, cell_scale, 0.0)
}

/// Impact lowers the cover the player sees. Impact 0 matches [`veg_draw_density`].
#[must_use]
pub fn veg_draw_density_after_impact(chunk_canopy: f32, cell_scale: f32, impact: f32) -> f32 {
    let base = (chunk_canopy.clamp(0.0, 1.0) * cell_scale.clamp(0.35, 1.35)).clamp(0.0, 1.0);
    (base * (1.0 - impact.clamp(0.0, 1.0) * 0.5)).clamp(0.0, 1.0)
}

/// Snow lies on the canopy. Depth 0 leaves the density unchanged.
#[must_use]
pub fn canopy_after_snow(canopy: f32, snow_depth: f32) -> f32 {
    let snow = snow_depth.clamp(0.0, 1.0);
    (canopy.clamp(0.0, 1.0) * (1.0 - snow * 0.45)).clamp(0.0, 1.0)
}

/// Snow thins the understory less than the canopy. Depth 0 leaves it unchanged.
#[must_use]
pub fn understory_after_snow(understory: f32, snow_depth: f32) -> f32 {
    let snow = snow_depth.clamp(0.0, 1.0);
    (understory.clamp(0.0, 1.0) * (1.0 - snow * 0.25)).clamp(0.0, 1.0)
}

/// Snow slows the regrowth step. Depth 0 leaves the drive unchanged.
#[must_use]
pub fn regrowth_drive_after_snow(drive: f32, snow_depth: f32) -> f32 {
    let snow = snow_depth.clamp(0.0, 1.0);
    drive.max(0.0) * (1.0 - snow * 0.6)
}

/// Burned ground breaks the stand more than the same roots on unburned ground.
#[must_use]
pub fn fragmentation_after_burn(root_strength: f32, burn_severity: f32) -> f32 {
    (0.35 + (1.0 - root_strength.clamp(0.0, 1.0)) * 0.4 + burn_severity.clamp(0.0, 1.0) * 0.2)
        .clamp(0.0, 1.0)
}

/// Heat breaks the stand further. The same amount of snow does not.
#[must_use]
pub fn fragmentation_after_heat(
    root_strength: f32,
    burn_severity: f32,
    heat: f32,
    snow_depth: f32,
) -> f32 {
    let base = fragmentation_after_burn(root_strength, burn_severity);
    let climate = heat.clamp(0.0, 1.0) * 0.12 - snow_depth.clamp(0.0, 1.0) * 0.12;
    (base + climate).clamp(0.0, 1.0)
}

/// Fog hides the stand. Clear air leaves concealment unchanged.
#[must_use]
pub fn concealment_after_fog(concealment: f32, fog_density: f32) -> f32 {
    let fog = fog_density.clamp(0.0, 1.0);
    (concealment.clamp(0.0, 1.0) * (1.0 - fog * 0.35)).clamp(0.0, 1.0)
}

/// Drought thins concealment. Full rain leaves the incoming value unchanged.
#[must_use]
pub fn concealment_after_rain(concealment: f32, rain: f32) -> f32 {
    let rain = rain.clamp(0.0, 1.0);
    (concealment.clamp(0.0, 1.0) * (0.72 + 0.28 * rain)).clamp(0.0, 1.0)
}

/// Heat consumes the surface fuel the stand is showing. Cold ground is unchanged.
#[must_use]
pub fn ground_fuel_after_heat(fuel: f32, heat: f32) -> f32 {
    (fuel.clamp(0.0, 1.0) * (1.0 - heat.clamp(0.0, 1.0) * 0.25)).clamp(0.0, 1.0)
}

/// Rain washes the smoke the stand is holding. Dry air leaves it unchanged.
#[must_use]
pub fn smoke_held_after_rain(smoke: f32, rain: f32) -> f32 {
    (smoke.clamp(0.0, 1.0) * (1.0 - rain.clamp(0.0, 1.0) * 0.5)).clamp(0.0, 1.0)
}

/// Rain lowers the fuel load the stand would pass to a fire. Dry air leaves it unchanged.
#[must_use]
pub fn fuel_load_after_rain(load: f32, rain: f32) -> f32 {
    (load.clamp(0.0, 1.0) * (1.0 - rain.clamp(0.0, 1.0) * 0.4)).clamp(0.0, 1.0)
}

/// Snow lies on the drawn stand. Depth 0 matches [`veg_draw_density`].
#[must_use]
pub fn veg_draw_density_under_snow(chunk_canopy: f32, cell_scale: f32, snow_depth: f32) -> f32 {
    canopy_after_snow(veg_draw_density(chunk_canopy, cell_scale), snow_depth)
}

fn mean_field(n: usize, v: &[f32]) -> Option<f32> {
    if v.len() != n || n == 0 {
        return None;
    }
    Some(v.iter().sum::<f32>() / n as f32)
}

fn mean_biome_weights(matrix: &ChunkCellMatrix) -> Option<BiomeWeights> {
    let n = (matrix.size.x * matrix.size.y) as usize;
    if matrix.weights.len() != n || n == 0 {
        return None;
    }
    let mut acc = BiomeWeights::default();
    for w in &matrix.weights {
        acc.marine += w.marine;
        acc.coastal += w.coastal;
        acc.arid += w.arid;
        acc.temperate += w.temperate;
        acc.boreal += w.boreal;
        acc.alpine += w.alpine;
        acc.wetland += w.wetland;
    }
    let c = n as f32;
    acc.marine /= c;
    acc.coastal /= c;
    acc.arid /= c;
    acc.temperate /= c;
    acc.boreal /= c;
    acc.alpine /= c;
    acc.wetland /= c;
    Some(acc.normalize())
}

/// Deterministic tick slice (tests + single integration site).
pub fn integrate_vegetation_field_step(
    dt_e: f32,
    matrix_opt: Option<&ChunkCellMatrix>,
    eco: &ChunkEcology,
    wx: &ChunkWeather,
    heat: f32,
    veg: &mut VegetationField,
) {
    integrate_vegetation_field_step_with_drivers(
        dt_e,
        matrix_opt,
        eco,
        wx,
        heat,
        &CanopyDrivers::default(),
        veg,
    );
}

fn clamp_to_biome(veg: &mut VegetationField, cap: f32) {
    veg.canopy_density = veg.canopy_density.min(cap);
    veg.understory_density = veg.understory_density.min(cap);
    veg.old_growth = veg.old_growth.min(cap);
}

/// Chunk-wide terrain reads of the vegetation step. Pure functions of the [`ChunkCellMatrix`]: callers
/// that tick every frame cache them per chunk and recompute only when the matrix changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VegMatrixAggregates {
    pub mean_moisture: f32,
    pub wetland: f32,
    pub landform_scale: f32,
}

impl VegMatrixAggregates {
    #[must_use]
    pub fn from_matrix(matrix: &ChunkCellMatrix) -> Self {
        let n = (matrix.size.x * matrix.size.y) as usize;
        Self {
            mean_moisture: mean_field(n, &matrix.moisture).unwrap_or(0.35),
            wetland: mean_biome_weights(matrix).map(|b| b.wetland).unwrap_or(0.0),
            landform_scale: landform_cover_scale(matrix),
        }
    }
}

/// Same step as [`integrate_vegetation_field_step`], with the canopy inputs applied in a fixed order:
/// clear cap, then target (population or biomass) with the succession floor, then smoothing, burn, snow.
pub fn integrate_vegetation_field_step_with_drivers(
    dt_e: f32,
    matrix_opt: Option<&ChunkCellMatrix>,
    eco: &ChunkEcology,
    wx: &ChunkWeather,
    heat: f32,
    drivers: &CanopyDrivers,
    veg: &mut VegetationField,
) {
    let terrain = if dt_e > 0.0 {
        matrix_opt.map(VegMatrixAggregates::from_matrix)
    } else {
        None
    };
    integrate_vegetation_field_step_from_aggregates(dt_e, terrain, eco, wx, heat, drivers, veg);
}

/// [`integrate_vegetation_field_step_with_drivers`] with the matrix reads precomputed.
pub fn integrate_vegetation_field_step_from_aggregates(
    dt_e: f32,
    terrain: Option<VegMatrixAggregates>,
    eco: &ChunkEcology,
    wx: &ChunkWeather,
    heat: f32,
    drivers: &CanopyDrivers,
    veg: &mut VegetationField,
) {
    let biome_cap = drivers.suitability_cap.clamp(0.0, 1.0);
    // Fire takes canopy through ceilings: a burnt share of the stand is not there to stand.
    let canopy_room = (1.0 - drivers.burn_canopy_loss).clamp(0.0, 1.0);
    let floor_room = (1.0 - drivers.burn_canopy_loss.max(drivers.burn_ground_loss)).clamp(0.0, 1.0);
    let canopy_cap = biome_cap * canopy_room;
    if let Some(seed) = drivers.seed_to {
        let s = seed.clamp(0.0, 1.0).min(canopy_cap);
        veg.canopy_density = veg.canopy_density.max(s);
        veg.understory_density = veg.understory_density.max(s * 0.65);
    }
    if let Some(cap) = drivers.clear_to {
        veg.canopy_density = veg.canopy_density.min(cap.clamp(0.0, 1.0));
    }
    // Existing cover on unsuitable ground clears on the first tick, even while paused.
    clamp_to_biome(veg, biome_cap);
    veg.canopy_density = veg.canopy_density.min(canopy_cap);
    veg.understory_density = veg.understory_density.min(biome_cap * floor_room);
    veg.old_growth = veg.old_growth.min(canopy_cap);
    if dt_e <= 0.0 {
        return;
    }

    let heat_c = heat.clamp(0.0, 1.0);
    let (mean_m, wetland_w) = terrain.map_or((0.35, 0.0), |t| (t.mean_moisture, t.wetland));

    let moisture_signal = mean_m * 0.55 + wx.soil_moisture * 0.45;
    let dryness_target = (0.62 - moisture_signal).max(0.0).min(1.0)
        * (1.0 - wx.rain_intensity * 0.75)
        * (0.85 + wx.wind_speed * 0.12);
    let dk = (0.22 * dt_e).min(0.22);
    veg.dryness = veg.dryness * (1.0 - dk) + dryness_target * dk;

    veg.burn_severity = (veg.burn_severity * (1.0 - 0.35 * dt_e) + heat_c * (0.55 + veg.dryness * 0.35) * dt_e * 1.25)
        .clamp(0.0, 1.0);

    let landform = terrain.map_or(1.0, |t| t.landform_scale);
    // Snow thins what the stand is heading for. Thinning the canopy itself every step compounded,
    // and a light fall stripped a forest to grass within seconds.
    let canopy_target = canopy_after_snow(
        match drivers.population_density {
            Some(p) => p * landform,
            None => (eco.biomass * 0.92 + eco.shade_factor * 0.35) * landform,
        }
        .max(drivers.succession_floor)
        .clamp(0.0, canopy_cap),
        wx.snow_depth,
    );
    // A forest that stood before the game began starts at the cover it would grow to. Climbing there
    // in the first seconds took every tile through the size steps at the same moment.
    let ck = if drivers.seed_to.is_some() { 1.0 } else { (0.16 * dt_e * drivers.growth_scale.clamp(0.0, 1.0)).min(0.28) };
    veg.canopy_density = veg.canopy_density * (1.0 - ck) + canopy_target * ck;
    veg.canopy_density = veg.canopy_density.min(canopy_cap);

    let understory_target = (veg.canopy_density * 0.65 * (1.0 - veg.burn_severity * 0.85) + eco.biomass * 0.15).clamp(0.0, 1.0);
    veg.understory_density = (veg.understory_density * (1.0 - ck)
        + understory_after_snow(understory_target, wx.snow_depth) * ck)
        .min(biome_cap * floor_room);

    veg.ground_fuel = ((veg.understory_density * 0.5 + veg.dryness * 0.45) * (1.0 + wetland_w * 0.35))
        .clamp(0.0, 1.0);
    veg.ground_fuel = ground_fuel_after_heat(veg.ground_fuel, heat_c);
    // Litter the fire already consumed is not there to burn again.
    veg.ground_fuel *= 1.0 - drivers.burn_ground_loss.clamp(0.0, 1.0);

    if biome_cap <= 0.0 {
        // No vegetation, no fuel (open water, bare rock, ice).
        veg.ground_fuel = 0.0;
    }

    veg.fuel_load = fuel_load_after_rain(
        (veg.ground_fuel * 0.55 + veg.canopy_density * 0.45 * (1.0 + veg.dryness * 0.4)).clamp(0.0, 1.0),
        wx.rain_intensity,
    );
    if biome_cap <= 0.0 {
        veg.fuel_load = 0.0;
    }

    match drivers.old_growth_target {
        Some(target) => veg.old_growth = target.clamp(0.0, 1.0),
        None => {
            let og_target = (eco.biomass * eco.regrowth_rate * 1.2).min(1.0);
            let ok = (0.05 * dt_e).min(0.12);
            veg.old_growth = veg.old_growth * (1.0 - ok) + og_target * ok;
        }
    }
    veg.old_growth = veg.old_growth.min(canopy_cap);

    veg.fragmentation =
        fragmentation_after_heat(eco.root_strength, veg.burn_severity, heat_c, wx.snow_depth);

    veg.smoke_absorption = smoke_held_after_rain(
        (veg.canopy_density * 0.75 + veg.understory_density * 0.35 + wx.fog_density * 0.4).clamp(0.0, 1.0),
        wx.rain_intensity,
    );

    veg.concealment = concealment_after_rain(
        concealment_after_fog(
            ((veg.canopy_density * 0.55 + veg.understory_density * 0.65)
                * (1.0 - wx.snow_depth * 0.35))
                .clamp(0.0, 1.0),
            wx.fog_density,
        ),
        wx.rain_intensity,
    );

    let regrow_drive = regrowth_drive_after_snow(
        (eco.regrowth_rate * moisture_signal * (1.0 - heat_c * 1.1).max(0.0)).clamp(0.0, 0.85),
        wx.snow_depth,
    );
    veg.regrowth_stage = (veg.regrowth_stage + regrow_drive * dt_e * 0.35 - veg.burn_severity * dt_e * 0.22)
        .clamp(0.0, 1.0);
}

pub fn succession_stage_from_vegetation(veg: &VegetationField, eco: &ChunkEcology) -> EcologicalSuccessionStage {
    if veg.burn_severity > 0.55 && veg.canopy_density < 0.22 {
        return EcologicalSuccessionStage::Bare;
    }
    if veg.regrowth_stage < 0.28 || (veg.burn_severity > 0.2 && veg.canopy_density < 0.35) {
        return EcologicalSuccessionStage::Grass;
    }
    if veg.regrowth_stage < 0.48 && eco.biomass < 0.42 {
        return EcologicalSuccessionStage::Shrub;
    }
    if eco.biomass < 0.58 || veg.old_growth < 0.22 {
        return EcologicalSuccessionStage::YoungForest;
    }
    if veg.old_growth < 0.55 {
        return EcologicalSuccessionStage::MatureForest;
    }
    EcologicalSuccessionStage::OldGrowth
}

pub fn derive_vegetation_structure(
    veg: &VegetationField,
    eco: &ChunkEcology,
    wetland_weight: f32,
    mean_moisture: f32,
) -> VegetationStructure {
    let w = wetland_weight.clamp(0.0, 1.0);
    if veg.burn_severity > 0.45 && veg.canopy_density < 0.3 {
        return VegetationStructure::BurnScar;
    }
    if veg.regrowth_stage < 0.38 && veg.burn_severity > 0.12 {
        return VegetationStructure::Regrowth;
    }
    if w > 0.38 && mean_moisture > 0.45 {
        return VegetationStructure::SwampForest;
    }
    if veg.old_growth > 0.52 && eco.biomass > 0.55 {
        return VegetationStructure::OldGrowth;
    }
    if veg.canopy_density > 0.72 {
        return VegetationStructure::DenseForest;
    }
    if veg.canopy_density > 0.48 {
        return VegetationStructure::MixedForest;
    }
    if veg.canopy_density > 0.22 {
        return VegetationStructure::SparseForest;
    }
    if veg.understory_density > 0.35 {
        return VegetationStructure::Shrubland;
    }
    VegetationStructure::Grass
}

pub(crate) fn spawn_vegetation_field_on_new_chunk(
    mut commands: Commands,
    q: Query<Entity, (Added<Chunk>, Without<VegetationField>)>,
) {
    for e in &q {
        commands.entity(e).insert(VegetationField::default());
    }
}

pub(crate) fn vegetation_field_tick(
    ctrl: Res<crate::systems::sim_control::SimControlState>,
    time: Res<Time>,
    mut q: Query<(
        Entity,
        Option<Ref<ChunkCellMatrix>>,
        &ChunkEcology,
        &ChunkWeather,
        &ChunkSimLod,
        Option<&crate::systems::fire::ChunkSurfaceFire>,
        &mut CanopyDrivers,
        &mut VegetationField,
    )>,
    mut terrain_cache: Local<
        bevy::platform::collections::HashMap<Entity, (bevy::ecs::change_detection::Tick, VegMatrixAggregates)>,
    >,
) {
    let _perf = crate::render::PerfScope::new("upd_eco_vegetation_field_tick");
    let dt = if ctrl.should_tick() { time.delta_secs() * ctrl.dt_scale() } else { 0.0 };

    let mut seen = 0usize;
    for (entity, matrix_opt, eco, wx, lod, fire_opt, mut drivers, mut veg) in &mut q {
        seen += 1;
        // Paused: only the start cover is applied, so a game that opens paused shows its forests.
        if dt <= 0.0 && drivers.seed_to.is_none() {
            continue;
        }
        let lod_s = lod.dt_scale();
        let dt_e = (dt * lod_s).max(f32::MIN_POSITIVE);
        let heat = fire_opt.map(|f| f.heat).unwrap_or(0.0);
        // Terrain reads are full-chunk passes (moisture mean, biome weights, curvature); the matrix
        // only changes on (re)materialize, so reuse the cached values until it does.
        // Keyed on the matrix change tick (not `is_changed`): this system returns early while paused,
        // and a change made during a paused frame must still invalidate the cache.
        let terrain = matrix_opt.map(|m| {
            let changed_at = m.last_changed();
            match terrain_cache.get(&entity) {
                Some((tick, agg)) if *tick == changed_at => *agg,
                _ => {
                    let fresh = VegMatrixAggregates::from_matrix(&m);
                    terrain_cache.insert(entity, (changed_at, fresh));
                    fresh
                }
            }
        });
        integrate_vegetation_field_step_from_aggregates(
            dt_e,
            terrain,
            eco,
            wx,
            heat,
            &drivers,
            &mut veg,
        );
        // Consume the one-shot clear (only when it was set: avoids marking the component changed).
        if drivers.clear_to.is_some() {
            drivers.clear_to = None;
        }
        if drivers.seed_to.is_some() {
            drivers.seed_to = None;
            drivers.settled = true;
        }
    }
    if terrain_cache.len() > seen {
        terrain_cache.retain(|e, _| q.contains(*e));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drivers_test_eco() -> ChunkEcology {
        ChunkEcology {
            biomass: 0.5,
            fire_risk: 0.1,
            regrowth_rate: 0.15,
            moisture_need: 0.4,
            root_strength: 0.5,
            shade_factor: 0.4,
            harvest_value: 0.2,
            disease_resistance: 0.5,
        }
    }

    fn run_canopy(drivers: CanopyDrivers, snow: f32, steps: usize) -> f32 {
        let eco = drivers_test_eco();
        let wx = ChunkWeather {
            snow_depth: snow,
            ..ChunkWeather::default()
        };
        let mut veg = VegetationField::default();
        for _ in 0..steps {
            integrate_vegetation_field_step_with_drivers(0.5, None, &eco, &wx, 0.0, &drivers, &mut veg);
        }
        veg.canopy_density
    }

    #[test]
    fn canopy_single_writer_is_deterministic_and_keeps_snow_effect() {
        let drivers = CanopyDrivers {
            population_density: Some(0.8),
            succession_floor: 0.1,
            clear_to: None,
            ..CanopyDrivers::default()
        };
        let a = run_canopy(drivers, 0.0, 40);
        assert_eq!(a, run_canopy(drivers, 0.0, 40));
        let snowy = run_canopy(drivers, 0.8, 40);
        assert!(snowy < a, "snow must still thin a program chunk: {snowy} vs {a}");
        // Population target pulls canopy above the biomass-only result.
        let biomass_only = run_canopy(CanopyDrivers::default(), 0.0, 40);
        assert!(a > biomass_only, "{a} vs {biomass_only}");
    }

    #[test]
    fn light_snow_thins_a_forest_a_little_however_many_frames_pass() {
        let drivers = CanopyDrivers { population_density: Some(0.8), ..Default::default() };
        let (eco, wx) = (drivers_test_eco(), ChunkWeather { snow_depth: 0.1, ..ChunkWeather::default() });
        let mut veg = VegetationField { canopy_density: 0.8, ..VegetationField::default() };
        for _ in 0..3600 {
            integrate_vegetation_field_step_with_drivers(1.0 / 60.0, None, &eco, &wx, 0.0, &drivers, &mut veg);
        }
        assert!(veg.canopy_density > 0.75 && veg.canopy_density < 0.8, "{}", veg.canopy_density);
    }

    /// At game start all forests climbed from the default cover together and their trees popped.
    #[test]
    fn a_forest_that_stands_at_the_start_does_not_grow_in_the_first_seconds() {
        let (eco, wx) = (drivers_test_eco(), ChunkWeather::default());
        let mut veg = VegetationField::default();
        let mut drivers = CanopyDrivers { population_density: Some(0.8), succession_floor: 0.5, seed_to: Some(0.9), ..Default::default() };
        let step = |d: &CanopyDrivers, veg: &mut VegetationField| {
            integrate_vegetation_field_step_with_drivers(0.05, None, &eco, &wx, 0.0, d, veg);
            veg.canopy_density
        };
        let first = step(&drivers, &mut veg);
        drivers.seed_to = None;
        let later = (0..600).map(|_| step(&drivers, &mut veg)).last().unwrap();
        assert!((first - 0.8).abs() < 1e-3 && (later - first).abs() < 1e-3, "{first} -> {later}");
    }

    #[test]
    fn canopy_clear_caps_cover_then_regrows() {
        let eco = drivers_test_eco();
        let wx = ChunkWeather::default();
        let mut veg = VegetationField {
            canopy_density: 0.9,
            ..VegetationField::default()
        };
        let clear = CanopyDrivers {
            clear_to: Some(CANOPY_CLEARED_DENSITY),
            ..CanopyDrivers::default()
        };
        integrate_vegetation_field_step_with_drivers(0.05, None, &eco, &wx, 0.0, &clear, &mut veg);
        assert!(veg.canopy_density < 0.2, "{}", veg.canopy_density);
        let after_clear = veg.canopy_density;
        for _ in 0..30 {
            integrate_vegetation_field_step_with_drivers(
                0.5,
                None,
                &eco,
                &wx,
                0.0,
                &CanopyDrivers::default(),
                &mut veg,
            );
        }
        assert!(veg.canopy_density > after_clear);
    }

    #[test]
    fn heat_raises_burn_severity_and_consumed_stand_lowers_the_canopy_ceiling() {
        let eco = ChunkEcology {
            biomass: 0.65,
            fire_risk: 0.2,
            regrowth_rate: 0.15,
            moisture_need: 0.4,
            root_strength: 0.4,
            shade_factor: 0.45,
            harvest_value: 0.2,
            disease_resistance: 0.5,
        };
        let wx = ChunkWeather {
            rain_intensity: 0.05,
            fog_density: 0.02,
            wind_speed: 0.35,
            visibility_factor: 0.95,
            soil_moisture: 0.35,
            ..Default::default()
        };
        let mut veg = VegetationField {
            canopy_density: 0.7,
            ..Default::default()
        };
        for _ in 0..120 {
            integrate_vegetation_field_step(0.05, None, &eco, &wx, 0.9, &mut veg);
        }
        assert!(veg.burn_severity > 0.2, "burn {}", veg.burn_severity);
        // Heat alone does not remove canopy; consumed stand does, through the drivers.
        assert!(veg.canopy_density > 0.4, "heat alone drained canopy to {}", veg.canopy_density);
        let burnt = CanopyDrivers {
            burn_canopy_loss: 0.6,
            ..CanopyDrivers::default()
        };
        let mut hit = veg;
        for _ in 0..120 {
            integrate_vegetation_field_step_with_drivers(0.05, None, &eco, &wx, 0.0, &burnt, &mut hit);
        }
        assert!(hit.canopy_density <= 0.4 + 1e-6, "ceiling {}", hit.canopy_density);
        // The stand grows back up to the ceiling once the loss is gone.
        for _ in 0..400 {
            integrate_vegetation_field_step_with_drivers(
                0.2,
                None,
                &eco,
                &wx,
                0.0,
                &CanopyDrivers::default(),
                &mut hit,
            );
        }
        assert!(hit.canopy_density > 0.4, "regrowth {}", hit.canopy_density);
    }

    #[test]
    fn steep_slope_thins_canopy_versus_flat() {
        let eco = ChunkEcology {
            biomass: 0.65,
            fire_risk: 0.2,
            regrowth_rate: 0.15,
            moisture_need: 0.4,
            root_strength: 0.4,
            shade_factor: 0.45,
            harvest_value: 0.2,
            disease_resistance: 0.5,
        };
        let wx = ChunkWeather {
            rain_intensity: 0.05,
            fog_density: 0.02,
            wind_speed: 0.1,
            visibility_factor: 0.95,
            soil_moisture: 0.5,
            ..Default::default()
        };
        let size = bevy::math::UVec2::new(8, 8);
        let mut flat = ChunkCellMatrix::new(size);
        flat.elevation.fill(0.4);
        let mut ramp = ChunkCellMatrix::new(size);
        for y in 0..size.y {
            for x in 0..size.x {
                let i = ramp.idx(x, y);
                ramp.elevation[i] = x as f32 / 7.0;
            }
        }
        let mut flat_veg = VegetationField::default();
        let mut ramp_veg = VegetationField::default();
        for _ in 0..80 {
            integrate_vegetation_field_step(0.2, Some(&flat), &eco, &wx, 0.0, &mut flat_veg);
            integrate_vegetation_field_step(0.2, Some(&ramp), &eco, &wx, 0.0, &mut ramp_veg);
        }
        assert!(
            ramp_veg.canopy_density < flat_veg.canopy_density - 0.02,
            "steep {} vs flat {}",
            ramp_veg.canopy_density,
            flat_veg.canopy_density
        );
    }

    #[test]
    fn veg_draw_follows_center_curvature() {
        use crate::terrain::generation::{cell_canopy_scale, cell_canopy_scales, ChunkCellMatrix};
        let size = bevy::math::UVec2::new(7, 7);
        let mut m = ChunkCellMatrix::new(size);
        m.elevation.fill(0.4);
        let hollow = m.idx(1, 1);
        let ridge = m.idx(5, 5);
        m.elevation[hollow] = 0.05;
        m.elevation[ridge] = 0.95;
        let cover = cell_canopy_scales(&m);
        let hollow_draw = veg_draw_density(0.6, cover[hollow]);
        let ridge_draw = veg_draw_density(0.6, cover[ridge]);
        assert!(hollow_draw > ridge_draw, "{hollow_draw} vs {ridge_draw}");
        let _ = cell_canopy_scale(0.0, 0.0);
    }

    #[test]
    fn impact_lowers_veg_draw_density() {
        let clear = veg_draw_density_after_impact(0.8, 1.0, 0.0);
        let hit = veg_draw_density_after_impact(0.8, 1.0, 1.0);
        assert!(hit < clear, "hit {hit} clear {clear}");
        assert!((clear - veg_draw_density(0.8, 1.0)).abs() < 1e-5);
    }

    #[test]
    fn burn_scar_structure_when_severity_high() {
        let eco = ChunkEcology::default();
        let veg = VegetationField {
            burn_severity: 0.72,
            canopy_density: 0.12,
            regrowth_stage: 0.1,
            ..Default::default()
        };
        assert_eq!(
            derive_vegetation_structure(&veg, &eco, 0.0, 0.3),
            VegetationStructure::BurnScar
        );
    }

    #[test]
    fn drain_snow_thins_canopy_against_bare_ground() {
        let bare = canopy_after_snow(0.8, 0.0);
        let snowy = canopy_after_snow(0.8, 1.0);
        assert!((bare - 0.8).abs() < 1e-5);
        assert!(snowy < bare, "{snowy} vs {bare}");
        assert!((snowy - 0.8 * 0.55).abs() < 1e-5);
    }

    #[test]
    fn live_understory_thins_in_snow() {
        let bare = understory_after_snow(0.8, 0.0);
        let snowy = understory_after_snow(0.8, 1.0);
        assert!((bare - 0.8).abs() < 1e-5);
        assert!(snowy < bare);
        assert!(snowy > canopy_after_snow(0.8, 1.0));
        assert!((snowy - 0.8 * 0.75).abs() < 1e-5);
    }

    #[test]
    fn push_snow_slows_regrowth_drive() {
        let open = regrowth_drive_after_snow(0.4, 0.0);
        let winter = regrowth_drive_after_snow(0.4, 1.0);
        assert!((open - 0.4).abs() < 1e-5);
        assert!(winter < open);
        assert!((winter - 0.4 * 0.4).abs() < 1e-5);
    }

    #[test]
    fn push_burn_raises_fragmentation() {
        let calm = fragmentation_after_burn(0.8, 0.0);
        let burned = fragmentation_after_burn(0.8, 1.0);
        assert!(burned > calm);
        assert!(burned <= 1.0);
    }

    #[test]
    fn next_fog_lowers_concealment() {
        let clear = concealment_after_fog(0.8, 0.0);
        let fogged = concealment_after_fog(0.8, 1.0);
        assert!((clear - 0.8).abs() < 1e-5);
        assert!(fogged < clear);
        assert!((fogged - 0.8 * 0.65).abs() < 1e-5);
    }

    #[test]
    fn next_heat_lowers_ground_fuel() {
        let cold = ground_fuel_after_heat(0.8, 0.0);
        let hot = ground_fuel_after_heat(0.8, 1.0);
        assert!((cold - 0.8).abs() < 1e-5);
        assert!(hot < cold);
        assert!((hot - 0.8 * 0.75).abs() < 1e-5);
    }

    #[test]
    fn cont_rain_lowers_held_smoke() {
        let dry = smoke_held_after_rain(0.8, 0.0);
        let wet = smoke_held_after_rain(0.8, 1.0);
        assert!((dry - 0.8).abs() < 1e-5);
        assert!((wet - 0.4).abs() < 1e-5);
    }

    #[test]
    fn cont_rain_lowers_the_stand_fuel_load() {
        let dry = fuel_load_after_rain(0.8, 0.0);
        let wet = fuel_load_after_rain(0.8, 1.0);
        assert!((dry - 0.8).abs() < 1e-5);
        assert!((wet - 0.8 * 0.6).abs() < 1e-5);
    }

    #[test]
    fn fold_drought_thins_concealment_against_rain() {
        let drought = concealment_after_rain(0.8, 0.0);
        let rain = concealment_after_rain(0.8, 1.0);
        assert!((rain - 0.8).abs() < 1e-5);
        assert!(drought < rain);
        assert!((drought - 0.8 * 0.72).abs() < 1e-5);
        let clamped = concealment_after_rain(2.0, 1.0);
        assert!((clamped - 1.0).abs() < 1e-5);
    }

    #[test]
    fn fold_heat_fragments_more_than_snow() {
        let hot = fragmentation_after_heat(0.6, 0.2, 1.0, 0.0);
        let cold = fragmentation_after_heat(0.6, 0.2, 0.0, 1.0);
        let even = fragmentation_after_heat(0.6, 0.2, 1.0, 1.0);
        let base = fragmentation_after_burn(0.6, 0.2);
        assert!(hot > cold);
        assert!(hot > base);
        assert!(cold < base);
        assert!((even - base).abs() < 1e-5);
        assert!(hot <= 1.0 && cold >= 0.0);
    }

    #[test]
    fn fold_zero_canopy_draws_nothing() {
        assert_eq!(veg_draw_density(0.0, 1.2), 0.0);
        assert_eq!(veg_draw_density(-0.4, 1.0), 0.0);
        assert_eq!(veg_draw_density_after_impact(0.0, 1.0, 0.3), 0.0);
    }

    #[test]
    fn fold_draw_density_clamps_to_one() {
        let full = veg_draw_density(1.0, 1.35);
        let over = veg_draw_density(4.0, 4.0);
        assert!((full - 1.0).abs() < 1e-5);
        assert!((over - 1.0).abs() < 1e-5);
        assert!(veg_draw_density_after_impact(1.0, 1.35, 0.0) <= 1.0);
    }

    #[test]
    fn fold_full_canopy_snow_clamps() {
        let bare = canopy_after_snow(2.0, 0.0);
        let deep = canopy_after_snow(2.0, 1.0);
        assert!((bare - 1.0).abs() < 1e-5);
        assert!(deep < bare);
        assert!(deep >= 0.0);
        assert!((deep - 0.55).abs() < 1e-5);
    }
}
