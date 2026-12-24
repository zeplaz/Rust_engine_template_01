//! LG-2 — succession memory + disturbance history on landscape topology graph.
//!
//! Charter: `src/dev/plan_landscape_grammar_exec_001_v1.md` §4.

use std::collections::VecDeque;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::landscape_grammar::{
    evaluate_landscape_program, LandscapeGrammarCatalog, LandscapeProgramEvaluation,
    LandscapeProgramOnChunk, LG1_PILOT_CHUNK, LG1_PILOT_PRESET_ID,
};
use super::vegetation_suitability::{clamp_stage_to_cap, update_chunk_vegetation_suitability};
use super::cell_stand::{ChunkCellStand, SCAR_FRACTION};
use super::vegetation_field::{CanopyDrivers, VegetationCanopySet, CANOPY_CLEARED_DENSITY};
use super::{ChunkEcology, VegetationField};

use crate::strategic::{
    footprint_affected_chunk_coords, CommitConstructionSiteEvent, StrategicRasterConfig,
};
use crate::systems::chunk_environment_set::ChunkEnvironmentSet;
use crate::systems::fire::{ChunkFuelProfile, ChunkSurfaceFire};
use crate::systems::sim_control::{SimTimeMicros, SIM_DAY_SECS};
use crate::systems::weather::ChunkWeather;
use crate::terrain::generation::{
    cell_canopy_scales, Chunk, ChunkCellMatrix, ChunkDerivedMetrics,
};

/// Topology succession stage on the landscape program graph (LG-2-001).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SuccessionTopologyStage {
    #[default]
    Grass,
    Shrub,
    YoungForest,
    OldGrowth,
    BurnScar,
}

/// Disturbance operator class (⊖ construction clear, fire, harvest).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DisturbanceKind {
    Fire,
    ConstructionClear,
    Harvest,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DisturbanceEvent {
    pub tick: u64,
    pub kind: DisturbanceKind,
    pub topology_kind: String,
}

/// Ring buffer of disturbance events per chunk partition (LG-2-002).
#[derive(Component, Clone, Debug, Default)]
pub struct DisturbanceHistory {
    pub events: VecDeque<DisturbanceEvent>,
    pub capacity: usize,
}

impl DisturbanceHistory {
    pub fn push(&mut self, event: DisturbanceEvent) {
        let cap = self.capacity.max(4);
        if self.events.len() >= cap {
            self.events.pop_front();
        }
        self.events.push_back(event);
    }

    pub fn last_fire_tick(&self) -> Option<u64> {
        self.events
            .iter()
            .rev()
            .find(|e| e.kind == DisturbanceKind::Fire)
            .map(|e| e.tick)
    }
}

/// Succession age + graph-linked stage (LG-2-001).
#[derive(Component, Clone, Debug, Default)]
pub struct SuccessionState {
    pub age_days: u32,
    pub stage: SuccessionTopologyStage,
    pub last_disturbance_tick: Option<u64>,
}

/// Human district program kind on land-use influence (LG-3-001).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LandUseDistrictKind {
    AgriculturalRiparian,
    IndustrialBarrier,
    MilitaryDefensive,
    SettlementPark,
    OldGrowthCore,
}

#[derive(Component, Clone, Debug)]
pub struct LandUseInfluence {
    pub district: LandUseDistrictKind,
    pub preset_id: String,
}

/// Graph-derived population scalar (LG-4-001) — not biome-only density.
#[derive(Component, Clone, Debug, Default)]
pub struct VegetationPopulation {
    pub instance_budget: u32,
    pub topology_kind_count: u32,
    pub mean_density: f32,
}

/// 4×4 subcell population grid per chunk (VEG-POPULATION-SUBCELL-001).
#[derive(Component, Clone, Debug)]
pub struct SubcellPopulationGrid {
    pub cells: [f32; 16],
}

impl Default for SubcellPopulationGrid {
    fn default() -> Self {
        Self { cells: [0.25; 16] }
    }
}

/// VEG-E02 — deterministic stand placements inside `instance_budget` (local cell indices).
#[derive(Component, Clone, Debug, Default)]
pub struct VegetationStandInstances {
    pub cells: Vec<u16>,
}

/// Pending harvest / sim-effect vegetation disturbances drained into history.
#[derive(Resource, Debug, Default)]
pub struct LandscapeDisturbanceQueue {
    pub pending: Vec<(IVec2, DisturbanceKind)>,
}

#[derive(Resource, Debug, Default, Clone)]
pub struct LandscapeGrammarLg2Stats {
    pub succession_ticks: u64,
    pub fire_disturbances: u32,
    pub construction_disturbances: u32,
    pub harvest_disturbances: u32,
    pub recovery_ticks: u32,
}

fn succession_stage_from_age(age_days: u32, burned: bool) -> SuccessionTopologyStage {
    if burned {
        return SuccessionTopologyStage::BurnScar;
    }
    match age_days {
        0..=30 => SuccessionTopologyStage::Grass,
        31..=120 => SuccessionTopologyStage::Shrub,
        121..=400 => SuccessionTopologyStage::YoungForest,
        _ => SuccessionTopologyStage::OldGrowth,
    }
}

pub fn attach_lg2_bundle_on_chunk(commands: &mut Commands, entity: Entity, pilot_old_growth: bool) {
    let (age, stage) = if pilot_old_growth {
        (520u32, SuccessionTopologyStage::OldGrowth)
    } else {
        (64u32, SuccessionTopologyStage::YoungForest)
    };
    commands.entity(entity).insert((
        SuccessionState {
            age_days: age,
            stage,
            last_disturbance_tick: None,
        },
        DisturbanceHistory {
            events: VecDeque::new(),
            capacity: 8,
        },
        VegetationPopulation::default(),
        SubcellPopulationGrid::default(),
        VegetationStandInstances::default(),
    ));
}

/// Ages stands by the game days that passed, the clock the per-cell regrowth uses. Nothing ages
/// while the sim is paused.
pub fn tick_succession_age_on_ecology(
    tick: Res<crate::systems::sim_control::SimTick>,
    sim_time: Option<Res<SimTimeMicros>>,
    mut last_day: Local<Option<u64>>,
    mut q: Query<(
        &mut SuccessionState,
        &DisturbanceHistory,
        Option<&ChunkSurfaceFire>,
        Option<&CanopyDrivers>,
        Option<&ChunkCellStand>,
    )>,
    mut witness: ResMut<LandscapeGrammarLg2Stats>,
) {
    let day = sim_time.map_or(0, |t| t.0 / (SIM_DAY_SECS * 1_000_000));
    let days = last_day.replace(day).map_or(0, |was| day.saturating_sub(was));
    let days = u32::try_from(days).unwrap_or(u32::MAX);
    for (mut state, history, fire, drivers, stand) in &mut q {
        let heat = fire.map(|f| f.heat).unwrap_or(0.0);
        // With per-cell stands the chunk is a burn scar when most of its stand burnt out (and stays one
        // while that holds); without them the chunk heat decides, as before.
        let burned_recently = match stand {
            Some(stand) => stand.burnt_fraction >= SCAR_FRACTION,
            None => {
                heat > 0.35
                    || history
                        .last_fire_tick()
                        .is_some_and(|t| tick.0.saturating_sub(t) < 120)
            }
        };
        if !burned_recently {
            state.age_days = state.age_days.saturating_add(days);
            if state.stage == SuccessionTopologyStage::BurnScar && state.age_days > 30 {
                witness.recovery_ticks = witness.recovery_ticks.saturating_add(1);
            }
        }
        let stage = succession_stage_from_age(state.age_days, burned_recently);
        // Biome suitability: unsuitable ground never reaches the stages that carry trees.
        state.stage = clamp_stage_to_cap(stage, drivers.map_or(1.0, |d| d.suitability_cap));
        state.last_disturbance_tick = history.events.back().map(|e| e.tick);
    }
    witness.succession_ticks = tick.0;
}

pub fn apply_fire_disturbance_on_heat(
    tick: Res<crate::systems::sim_control::SimTick>,
    fire_q: Query<
        (Entity, &ChunkSurfaceFire, Option<&ChunkCellStand>),
        Or<(Added<ChunkSurfaceFire>, Changed<ChunkSurfaceFire>)>,
    >,
    mut history_q: Query<&mut DisturbanceHistory>,
    mut succession_q: Query<&mut SuccessionState>,
    program_q: Query<&LandscapeProgramOnChunk>,
    mut witness: ResMut<LandscapeGrammarLg2Stats>,
) {
    for (entity, fire, stand) in &fire_q {
        // A chunk with per-cell stands scars when most of the stand burnt out; otherwise chunk heat.
        let burnt_out = match stand {
            Some(stand) => stand.burnt_fraction >= SCAR_FRACTION,
            None => fire.heat > 0.35,
        };
        if !burnt_out {
            continue;
        }
        let Ok(mut history) = history_q.get_mut(entity) else {
            continue;
        };
        let topology = program_q
            .get(entity)
            .ok()
            .and_then(|p| p.evaluation.topology_kinds.first().cloned())
            .unwrap_or_else(|| "Patch".into());
        let stage_before = succession_q
            .get(entity)
            .map(|s| s.stage)
            .unwrap_or(SuccessionTopologyStage::OldGrowth);
        if stage_before != SuccessionTopologyStage::BurnScar {
            history.push(DisturbanceEvent {
                tick: tick.0,
                kind: DisturbanceKind::Fire,
                topology_kind: topology,
            });
            if let Ok(mut succ) = succession_q.get_mut(entity) {
                succ.stage = SuccessionTopologyStage::BurnScar;
                // Per-cell stands regrow on their own clocks and leave unburnt trees their age.
                if stand.is_none() {
                    succ.age_days = 0;
                }
            }
            witness.fire_disturbances = witness.fire_disturbances.saturating_add(1);
        }
    }
}

/// VEG-D03 — harvested land regrows from the start: succession resets to age 0 / `Grass`
/// and the canopy writer is asked (one-shot) to cap cover at [`CANOPY_CLEARED_DENSITY`].
fn reset_chunk_vegetation_for_clear(
    tick: u64,
    succession: Option<&mut SuccessionState>,
    drivers: Option<&mut CanopyDrivers>,
) {
    if let Some(succ) = succession {
        succ.age_days = 0;
        succ.stage = SuccessionTopologyStage::Grass;
        succ.last_disturbance_tick = Some(tick);
    }
    if let Some(drivers) = drivers {
        drivers.clear_to = Some(CANOPY_CLEARED_DENSITY);
    }
}

/// Notes new works in the chunk's history. The trees they take are cleared cell by cell
/// ([`super::stand_works`]); the rest of the chunk keeps its stand.
pub fn apply_construction_clear_disturbance(
    tick: Res<crate::systems::sim_control::SimTick>,
    events: Option<MessageReader<CommitConstructionSiteEvent>>,
    raster: Option<Res<StrategicRasterConfig>>,
    mut chunk_q: Query<(&Chunk, &mut DisturbanceHistory)>,
    mut witness: ResMut<LandscapeGrammarLg2Stats>,
) {
    let Some(mut events) = events else {
        return;
    };
    let cells = raster
        .map(|r| r.cells_per_chunk)
        .unwrap_or(UVec2::new(32, 32));
    for ev in events.read() {
        let coords = footprint_affected_chunk_coords(ev.origin, ev.footprint, cells);
        for cc in coords {
            for (chunk, mut history) in &mut chunk_q {
                if chunk.coord != cc {
                    continue;
                }
                history.push(DisturbanceEvent {
                    tick: tick.0,
                    kind: DisturbanceKind::ConstructionClear,
                    topology_kind: "BuildingFootprint".into(),
                });
                witness.construction_disturbances =
                    witness.construction_disturbances.saturating_add(1);
            }
        }
    }
}

/// CDR-A-FIRE-HARVEST-WIRE-001 — post-fire harvest via SimEffect spine (not direct queue poke).
pub fn push_post_fire_harvest_sim_effect(
    queue: &mut crate::sim::effects::SimEffectQueue,
    chunk: IVec2,
) {
    use crate::sim::effects::{SimEffectEvent, SimEffectKind, SimEffectSource};
    queue.push(SimEffectEvent {
        source: SimEffectSource::Ecology,
        cause_id: "CDR-A-FIRE-HARVEST-WIRE-001".into(),
        parent_effect_id: None,
        kind: SimEffectKind::LandscapeDisturbance {
            chunk,
            harvest: true,
        },
    });
}

pub fn drain_landscape_disturbance_queue(
    tick: Res<crate::systems::sim_control::SimTick>,
    mut queue: ResMut<LandscapeDisturbanceQueue>,
    mut chunk_q: Query<(
        &Chunk,
        &mut DisturbanceHistory,
        Option<&mut SuccessionState>,
        Option<&mut CanopyDrivers>,
    )>,
    mut witness: ResMut<LandscapeGrammarLg2Stats>,
) {
    let pending = std::mem::take(&mut queue.pending);
    for (coord, kind) in pending {
        for (chunk, mut history, succession, drivers) in &mut chunk_q {
            if chunk.coord != coord {
                continue;
            }
            history.push(DisturbanceEvent {
                tick: tick.0,
                kind,
                topology_kind: "SimEffect".into(),
            });
            match kind {
                DisturbanceKind::Harvest => {
                    witness.harvest_disturbances = witness.harvest_disturbances.saturating_add(1);
                    reset_chunk_vegetation_for_clear(
                        tick.0,
                        succession.map(Mut::into_inner),
                        drivers.map(Mut::into_inner),
                    );
                }
                // Works clear their own cells; fire is handled by `apply_fire_disturbance_on_heat`.
                DisturbanceKind::ConstructionClear | DisturbanceKind::Fire => {}
            }
        }
    }
}

/// Canopy and old-growth input only: succession sets a canopy floor and an old-growth target.
/// `vegetation_field_tick` writes `canopy_density` and `old_growth` (VEG-C07), so the fuel bridge reads the result next frame.
pub fn sync_fuel_bridge_from_succession(
    mut q: Query<(&SuccessionState, &mut ChunkFuelProfile, &mut CanopyDrivers)>,
) {
    for (succ, mut fuel, mut drivers) in &mut q {
        let og: f32 = match succ.stage {
            SuccessionTopologyStage::OldGrowth => 0.85,
            SuccessionTopologyStage::YoungForest => 0.45,
            SuccessionTopologyStage::Shrub => 0.2,
            SuccessionTopologyStage::Grass => 0.05,
            SuccessionTopologyStage::BurnScar => 0.02,
        };
        let og = og.min(drivers.suitability_cap);
        drivers.old_growth_target = Some(og);
        fuel.old_growth = og;
        drivers.succession_floor = og * 0.6;
    }
}

pub fn attach_lg2_components_on_pilot(
    catalog: Res<LandscapeGrammarCatalog>,
    mut commands: Commands,
    q: Query<
        (Entity, &Chunk, &ChunkEcology, &VegetationField, &ChunkWeather),
        Without<SuccessionState>,
    >,
) {
    let Some(preset) = catalog.presets.get(LG1_PILOT_PRESET_ID) else {
        return;
    };
    for (entity, chunk, ecology, veg, weather) in &q {
        if chunk.coord != LG1_PILOT_CHUNK {
            continue;
        }
        let _evaluation = evaluate_landscape_program(preset, chunk.coord, ecology, veg, weather);
        attach_lg2_bundle_on_chunk(&mut commands, entity, true);
    }
}

pub fn derive_vegetation_population_from_graph(
    mut q: Query<(
        &LandscapeProgramOnChunk,
        &SuccessionState,
        &mut VegetationPopulation,
        &mut CanopyDrivers,
    )>,
) {
    for (program, succ, mut pop, mut drivers) in &mut q {
        let eval = &program.evaluation;
        let cap = drivers.suitability_cap.clamp(0.0, 1.0);
        let stage_factor = match succ.stage {
            SuccessionTopologyStage::Grass => 0.35,
            SuccessionTopologyStage::Shrub => 0.55,
            SuccessionTopologyStage::YoungForest => 0.75,
            SuccessionTopologyStage::OldGrowth => 1.0,
            SuccessionTopologyStage::BurnScar => 0.15,
        };
        pop.topology_kind_count = eval.topology_kind_count.max(1) as u32;
        // Biome ceiling applies to every population output: no instances, no density on water.
        // CLOSE-T1: cover comes from the succession stage (each lands inside its own band of
        // `max_stage_for_canopy_cap`: grass < 0.2 ≤ shrub < 0.45 ≤ young < 0.75 ≤ old); plant-kind
        // diversity only nudges it. `kinds × 0.08` treated diversity as cover, kept canopy < 0.2,
        // so every live cell was coded Grass and no live tree was ever drawn (only burnt snags).
        let diversity = (0.85 + 0.03 * eval.topology_kind_count as f32).min(1.0);
        pop.mean_density =
            (stage_canopy_cover(succ.stage) * diversity).clamp(0.05, 1.0).min(cap);
        pop.instance_budget =
            (pop.topology_kind_count.saturating_mul(8) as f32 * stage_factor * cap) as u32;
        drivers.population_density = Some(pop.mean_density);
        // VEG-E02: SubcellPopulationGrid is filled from terrain in sync_stand_instances_from_terrain.
    }
}

/// Age (game days) at/after which a chunk counts as an established (world-start) stand.
pub const MATURE_STAND_AGE_DAYS: u32 = 400;

/// Once per chunk: a stand that starts mature (world-gen) begins at its population canopy
/// instead of growing from zero — sets the one-shot `CanopyDrivers::seed_to` that the canopy
/// writer (`vegetation_field_tick`) applies. Burned / cleared chunks regrow as before.
pub fn seed_mature_canopy_system(
    mut q: Query<(Entity, &SuccessionState, &VegetationPopulation, &mut CanopyDrivers)>,
    mut seeded: Local<std::collections::HashSet<Entity>>,
) {
    for (e, succ, pop, mut drivers) in &mut q {
        if seeded.contains(&e) || pop.mean_density <= 0.0 {
            continue;
        }
        seeded.insert(e);
        if succ.age_days >= MATURE_STAND_AGE_DAYS {
            drivers.seed_to = Some(pop.mean_density);
        }
    }
}

/// Canopy cover a stand carries at each succession stage (VEG-C07 population target).
#[must_use]
pub fn stage_canopy_cover(stage: SuccessionTopologyStage) -> f32 {
    match stage {
        SuccessionTopologyStage::BurnScar => 0.05,
        SuccessionTopologyStage::Grass => 0.12,
        SuccessionTopologyStage::Shrub => 0.32,
        SuccessionTopologyStage::YoungForest => 0.6,
        SuccessionTopologyStage::OldGrowth => 0.9,
    }
}

#[must_use]
pub fn subcell_mean_density(grid: &SubcellPopulationGrid) -> f32 {
    grid.cells.iter().copied().sum::<f32>() / grid.cells.len() as f32
}

fn instance_cell_hash(chunk: IVec2, idx: u16) -> u32 {
    let mut x = (chunk.x as u32)
        .wrapping_mul(0x9E37_79B9)
        ^ (chunk.y as u32).wrapping_mul(0x85EB_CA6B)
        ^ u32::from(idx).wrapping_mul(0xC2B2_AE35);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^ (x >> 15)
}

#[must_use]
fn cell_cover_score(
    idx: usize,
    scales: &[f32],
    matrix: &ChunkCellMatrix,
    derived: Option<&ChunkDerivedMetrics>,
) -> f32 {
    if matrix
        .water
        .get(idx)
        .copied()
        .unwrap_or_default()
        .is_open_water()
    {
        return 0.0;
    }
    let scale = scales.get(idx).copied().unwrap_or(0.0);
    if scale < 0.02 {
        return 0.0;
    }
    let drain = derived
        .and_then(|d| d.drainage.get(idx).copied())
        .unwrap_or(0.5)
        .clamp(0.0, 1.0);
    scale * (0.5 + 0.5 * drain)
}

/// VEG-E02 — 4×4 subcell means from canopy scale × drainage (open water = 0).
pub fn fill_subcell_from_terrain(
    subcell: &mut SubcellPopulationGrid,
    matrix: &ChunkCellMatrix,
    derived: Option<&ChunkDerivedMetrics>,
    mean_density: f32,
    cap: f32,
) {
    let scales = cell_canopy_scales(matrix);
    let w = matrix.size.x.max(1);
    let h = matrix.size.y.max(1);
    for i in 0..16 {
        let sx = (i % 4) as u32;
        let sy = (i / 4) as u32;
        let x0 = sx * w / 4;
        let x1 = ((sx + 1) * w / 4).max(x0 + 1);
        let y0 = sy * h / 4;
        let y1 = ((sy + 1) * h / 4).max(y0 + 1);
        let mut acc = 0.0f32;
        let mut n = 0u32;
        for y in y0..y1 {
            for x in x0..x1 {
                let idx = matrix.idx(x, y);
                let score = cell_cover_score(idx, &scales, matrix, derived);
                if score <= 0.0 {
                    continue;
                }
                acc += score;
                n += 1;
            }
        }
        let v = if n == 0 {
            0.0
        } else {
            (acc / n as f32) * mean_density
        };
        subcell.cells[i] = v.clamp(0.0, 1.0).min(cap);
    }
}

/// VEG-E02 — highest-scoring land cells, bounded by `budget`, order-stable for the same inputs.
#[must_use]
pub fn pick_stand_instance_cells(
    matrix: &ChunkCellMatrix,
    derived: Option<&ChunkDerivedMetrics>,
    budget: u32,
    chunk_coord: IVec2,
) -> Vec<u16> {
    if budget == 0 {
        return Vec::new();
    }
    let scales = cell_canopy_scales(matrix);
    let n = (matrix.size.x as usize).saturating_mul(matrix.size.y as usize);
    let mut scored: Vec<(u32, u16)> = Vec::new();
    for idx in 0..n {
        let score = cell_cover_score(idx, &scales, matrix, derived);
        if score <= 0.0 {
            continue;
        }
        let bits = (score * 1_000_000.0) as u32;
        let mix = bits.saturating_add(instance_cell_hash(chunk_coord, idx as u16) % 17);
        scored.push((mix, idx as u16));
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.truncate(budget as usize);
    scored.sort_by_key(|(_, idx)| *idx);
    scored.into_iter().map(|(_, i)| i).collect()
}

/// Scalar inputs of [`sync_stand_instances_from_terrain`] besides the terrain itself, as bits so an
/// unchanged chunk compares equal without float tolerance.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct StandSyncKey {
    mean_density: u32,
    instance_budget: u32,
    cap: u32,
}

/// After graph population — overwrite the 4×4 bias grid with terrain and spawn stand instances.
///
/// The grid and the stand placements are pure functions of the chunk's terrain (matrix + derived
/// metrics) and three population scalars. They are recomputed only when one of those moved; an
/// unchanged chunk keeps its grid and placements (the per-cell canopy scales cost two full-chunk
/// slope/curvature passes per call, which ran for every chunk every frame).
pub fn sync_stand_instances_from_terrain(
    mut commands: Commands,
    mut q: Query<(
        Entity,
        &Chunk,
        Ref<ChunkCellMatrix>,
        &VegetationPopulation,
        Option<Ref<ChunkDerivedMetrics>>,
        Option<&mut CanopyDrivers>,
        &mut SubcellPopulationGrid,
        Option<&mut VegetationStandInstances>,
    )>,
    mut last_inputs: Local<bevy::platform::collections::HashMap<Entity, StandSyncKey>>,
) {
    let mut seen = 0usize;
    for (entity, chunk, matrix, pop, derived, mut drivers, mut subcell, instances) in &mut q {
        seen += 1;
        let cap = drivers
            .as_ref()
            .map(|d| d.suitability_cap.clamp(0.0, 1.0))
            .unwrap_or(1.0);
        let key = StandSyncKey {
            mean_density: pop.mean_density.to_bits(),
            instance_budget: pop.instance_budget,
            cap: cap.to_bits(),
        };
        let terrain_changed = matrix.is_changed()
            || derived.as_ref().is_some_and(|d| d.is_changed());
        let stale = terrain_changed
            || subcell.is_added()
            || instances.is_none()
            || last_inputs.get(&entity) != Some(&key);
        if stale {
            let derived = derived.as_deref();
            fill_subcell_from_terrain(subcell.as_mut(), &matrix, derived, pop.mean_density, cap);
            let cells = pick_stand_instance_cells(&matrix, derived, pop.instance_budget, chunk.coord);
            if let Some(mut inst) = instances {
                inst.cells = cells;
            } else {
                commands
                    .entity(entity)
                    .insert(VegetationStandInstances { cells });
            }
            last_inputs.insert(entity, key);
        }
        // Terrain grid is the population read: canopy tick consumes this density, not the index bias.
        // `derive_vegetation_population_from_graph` rewrites it every frame, so restore it every frame.
        if let Some(d) = drivers.as_mut() {
            d.population_density = Some(subcell_mean_density(&subcell));
        }
    }
    // Drop keys of despawned chunks (count only shrinks on despawn / world regen).
    if last_inputs.len() > seen {
        last_inputs.retain(|e, _| q.contains(*e));
    }
}



#[must_use]
pub fn lg4_preview_witness_green(eval: &LandscapeProgramEvaluation) -> bool {
    eval.topology_kind_count >= 3
}

/// Runtime preview proof — topology tint bias on ≥1 program chunks (CDR-A-LG4-PIXEL-REOPEN-001).
#[must_use]
pub fn lg4_preview_operator_visible(tint_visible_chunks: u32, eval: &LandscapeProgramEvaluation) -> bool {
    lg4_preview_witness_green(eval) && tint_visible_chunks >= 1
}





/// Merge harness-wide max topology stats into pilot eval for witness refresh.
#[must_use]
pub fn merge_harness_eval_summary(
    mut eval: LandscapeProgramEvaluation,
    max_nested_depth: usize,
    max_topology_kind_count: usize,
) -> LandscapeProgramEvaluation {
    eval.nested_depth_max = eval.nested_depth_max.max(max_nested_depth);
    eval.topology_kind_count = eval
        .topology_kind_count
        .max(max_topology_kind_count);
    eval
}







pub fn landscape_grammar_lg2_plugin(app: &mut App) {
    app.init_resource::<LandscapeGrammarLg2Stats>()
        .init_resource::<LandscapeDisturbanceQueue>()
        .add_systems(
            Update,
            (
                update_chunk_vegetation_suitability,
                attach_lg2_components_on_pilot,
                tick_succession_age_on_ecology,
                apply_fire_disturbance_on_heat,
                apply_construction_clear_disturbance,
                drain_landscape_disturbance_queue,
                sync_fuel_bridge_from_succession,
                derive_vegetation_population_from_graph,
                sync_stand_instances_from_terrain,
            )
                .chain()
                .in_set(ChunkEnvironmentSet::Ecology)
                .in_set(VegetationCanopySet::Inputs),
        );
}

#[cfg(test)]
mod tests {
    use super::*;
    
    
    
    use crate::strategic::{
        BuildSiteTile, CommitConstructionSiteEvent, FootprintTiles, LayerType, SiteArchetype,
        SiteId, StrategicRasterConfig,
    };
    use crate::systems::sim_control::SimTick;







    #[test]
    fn live_fire_disturbance_old_growth_to_burn_scar() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SimTick>()
            .init_resource::<LandscapeGrammarLg2Stats>()
            .add_systems(Update, apply_fire_disturbance_on_heat);

        let entity = app
            .world_mut()
            .spawn((
                Chunk {
                    coord: LG1_PILOT_CHUNK,
                },
                ChunkSurfaceFire {
                    heat: 0.9,
                    fuel: 0.5,
                },
                SuccessionState {
                    age_days: 500,
                    stage: SuccessionTopologyStage::OldGrowth,
                    last_disturbance_tick: None,
                },
                DisturbanceHistory {
                    events: VecDeque::new(),
                    capacity: 8,
                },
            ))
            .id();

        app.update();

        let witness = app.world().resource::<LandscapeGrammarLg2Stats>();
        assert!(
            witness.fire_disturbances >= 1,
            "fire_disturbances={}",
            witness.fire_disturbances
        );
        let succ = app.world().get::<SuccessionState>(entity).unwrap();
        assert_eq!(succ.stage, SuccessionTopologyStage::BurnScar);

        let history = app.world().get::<DisturbanceHistory>(entity).unwrap();
        assert_eq!(history.events.back().map(|e| e.kind), Some(DisturbanceKind::Fire));
    }

    #[test]
    fn construction_disturbance_maps_footprint_chunk() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SimTick>()
            .init_resource::<LandscapeGrammarLg2Stats>()
            .init_resource::<StrategicRasterConfig>()
            .add_message::<CommitConstructionSiteEvent>()
            .add_systems(Update, apply_construction_clear_disturbance);

        let target = IVec2::new(2, 2);
        app.world_mut().spawn((
            Chunk { coord: target },
            DisturbanceHistory {
                events: VecDeque::new(),
                capacity: 8,
            },
        ));

        app.world_mut().write_message(CommitConstructionSiteEvent {
            site_id: SiteId::UNASSIGNED,
            owner: Entity::PLACEHOLDER,
            archetype: SiteArchetype::Factory,
            origin: BuildSiteTile { x: 64, z: 64 },
            footprint: FootprintTiles {
                width: 2,
                depth: 2,
            },
            layer: LayerType::Surface,
            catalog_id: None,
            placement: None,
            start_built: false,
            package_revision: 0,
            recall_from: None,
            recall_reason: None,
            equipment_state: None,
        });

        app.update();

        let witness = app.world().resource::<LandscapeGrammarLg2Stats>();
        assert!(
            witness.construction_disturbances >= 1,
            "construction_disturbances={}",
            witness.construction_disturbances
        );
    }

    #[test]
    fn recovery_advances_after_fire_clears() {
        let mut history = DisturbanceHistory {
            events: VecDeque::new(),
            capacity: 8,
        };
        history.push(DisturbanceEvent {
            tick: 1,
            kind: DisturbanceKind::Fire,
            topology_kind: "Patch".into(),
        });
        let stage = succession_stage_from_age(15, false);
        assert_eq!(stage, SuccessionTopologyStage::Grass);
    }

    #[test]
    fn harvest_queue_drains_to_history() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SimTick>()
            .init_resource::<LandscapeGrammarLg2Stats>()
            .init_resource::<LandscapeDisturbanceQueue>()
            .add_systems(Update, drain_landscape_disturbance_queue);

        app.world_mut().spawn((
            Chunk {
                coord: IVec2::ZERO,
            },
            DisturbanceHistory {
                events: VecDeque::new(),
                capacity: 8,
            },
        ));
        app.world_mut()
            .resource_mut::<LandscapeDisturbanceQueue>()
            .pending
            .push((IVec2::ZERO, DisturbanceKind::Harvest));

        app.update();

        let witness = app.world().resource::<LandscapeGrammarLg2Stats>();
        assert_eq!(witness.harvest_disturbances, 1);
    }

    #[test]
    fn harvest_resets_succession_and_requests_canopy_clear() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SimTick>()
            .init_resource::<LandscapeGrammarLg2Stats>()
            .init_resource::<LandscapeDisturbanceQueue>()
            .add_systems(Update, drain_landscape_disturbance_queue);
        let entity = app
            .world_mut()
            .spawn((
                Chunk { coord: IVec2::ZERO },
                DisturbanceHistory {
                    events: VecDeque::new(),
                    capacity: 8,
                },
                SuccessionState {
                    age_days: 500,
                    stage: SuccessionTopologyStage::OldGrowth,
                    last_disturbance_tick: None,
                },
                CanopyDrivers::default(),
            ))
            .id();
        app.world_mut()
            .resource_mut::<LandscapeDisturbanceQueue>()
            .pending
            .push((IVec2::ZERO, DisturbanceKind::Harvest));
        app.update();
        let succ = app.world().get::<SuccessionState>(entity).unwrap();
        assert_eq!(succ.age_days, 0);
        assert_eq!(succ.stage, SuccessionTopologyStage::Grass);
        let drivers = app.world().get::<CanopyDrivers>(entity).unwrap();
        assert_eq!(drivers.clear_to, Some(CANOPY_CLEARED_DENSITY));
    }

    #[test]
    fn new_works_leave_the_rest_of_the_chunk_standing() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SimTick>()
            .init_resource::<LandscapeGrammarLg2Stats>()
            .init_resource::<StrategicRasterConfig>()
            .add_message::<CommitConstructionSiteEvent>()
            .add_systems(Update, apply_construction_clear_disturbance);
        let entity = app
            .world_mut()
            .spawn((
                Chunk {
                    coord: IVec2::new(2, 2),
                },
                DisturbanceHistory {
                    events: VecDeque::new(),
                    capacity: 8,
                },
                SuccessionState {
                    age_days: 500,
                    stage: SuccessionTopologyStage::OldGrowth,
                    last_disturbance_tick: None,
                },
                CanopyDrivers::default(),
            ))
            .id();
        app.world_mut().write_message(CommitConstructionSiteEvent {
            site_id: SiteId::UNASSIGNED,
            owner: Entity::PLACEHOLDER,
            archetype: SiteArchetype::Factory,
            origin: BuildSiteTile { x: 64, z: 64 },
            footprint: FootprintTiles {
                width: 2,
                depth: 2,
            },
            layer: LayerType::Surface,
            catalog_id: None,
            placement: None,
            start_built: false,
            package_revision: 0,
            recall_from: None,
            recall_reason: None,
            equipment_state: None,
        });
        app.update();
        let succ = app.world().get::<SuccessionState>(entity).unwrap();
        assert_eq!(succ.age_days, 500);
        assert_eq!(succ.stage, SuccessionTopologyStage::OldGrowth);
        assert_eq!(app.world().get::<CanopyDrivers>(entity).unwrap().clear_to, None);
    }

    #[test]
    fn stands_age_by_game_days_not_by_frames() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SimTick>()
            .init_resource::<SimTimeMicros>()
            .init_resource::<LandscapeGrammarLg2Stats>()
            .add_systems(Update, tick_succession_age_on_ecology);
        let entity = app
            .world_mut()
            .spawn((
                SuccessionState {
                    age_days: 0,
                    stage: SuccessionTopologyStage::Grass,
                    last_disturbance_tick: None,
                },
                DisturbanceHistory::default(),
            ))
            .id();
        for _ in 0..500 {
            app.update();
        }
        assert_eq!(app.world().get::<SuccessionState>(entity).unwrap().age_days, 0);
        app.world_mut().resource_mut::<SimTimeMicros>().0 = 31 * SIM_DAY_SECS * 1_000_000;
        app.update();
        let succ = app.world().get::<SuccessionState>(entity).unwrap();
        assert_eq!((succ.age_days, succ.stage), (31, SuccessionTopologyStage::Shrub));
    }


    #[test]
    fn veg_e02_instances_are_deterministic_bounded_and_skip_water() {
        use crate::terrain::generation::WaterClass;
        use bevy::math::UVec2;

        let mut matrix = ChunkCellMatrix::new(UVec2::new(8, 8));
        matrix.elevation.fill(0.4);
        matrix.water[0] = WaterClass::Lake;
        matrix.water[1] = WaterClass::River;
        let mut derived = ChunkDerivedMetrics::from_chunk_matrix(&matrix);
        for (i, d) in derived.drainage.iter_mut().enumerate() {
            *d = if i == 63 { 1.0 } else { 0.1 };
        }
        let a = pick_stand_instance_cells(&matrix, Some(&derived), 4, IVec2::new(2, 3));
        let b = pick_stand_instance_cells(&matrix, Some(&derived), 4, IVec2::new(2, 3));
        assert_eq!(a, b);
        assert!(a.len() <= 4);
        assert!(!a.contains(&0), "open water must not spawn");
        assert!(!a.contains(&1), "open water must not spawn");
        let mut sub = SubcellPopulationGrid::default();
        fill_subcell_from_terrain(&mut sub, &matrix, Some(&derived), 0.8, 1.0);
        assert!(sub.cells.iter().any(|c| *c > 0.0));
        assert!(subcell_mean_density(&sub) > 0.0);
        let mut capped = SubcellPopulationGrid::default();
        fill_subcell_from_terrain(&mut capped, &matrix, Some(&derived), 0.8, 0.1);
        assert!(capped.cells.iter().all(|c| *c <= 0.1001));
    }
}

#[cfg(test)]
mod close_t1_tests {
    use super::*;
    use crate::systems::ecology::max_stage_for_canopy_cap;

    /// CLOSE-T1: each succession stage's canopy cover codes back to the same stage, so forest
    /// stages produce live tree cells (not Grass).
    #[test]
    fn close_t1_stage_cover_round_trips() {
        for stage in [
            SuccessionTopologyStage::Grass,
            SuccessionTopologyStage::Shrub,
            SuccessionTopologyStage::YoungForest,
            SuccessionTopologyStage::OldGrowth,
        ] {
            for kinds in [1u32, 3, 8] {
                let d = (0.85 + 0.03 * kinds as f32).min(1.0);
                assert_eq!(max_stage_for_canopy_cap(stage_canopy_cover(stage) * d), stage, "{stage:?} k={kinds}");
            }
        }
    }
}
