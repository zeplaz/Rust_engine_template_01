//! General surface-water schedule: seed the map field â†’ step on the sim clock â†’ project â†’ gauges
//! â†’ substrate.
//!
//! WM-1: one field covers the whole map. It is seeded once the world exists (every chunk is
//! present), from the real chunk elevation and the world's static water; nobody requests a region.

use bevy::prelude::*;

use crate::systems::sim_control::{SimControlSystemSet, SimStepClock};
use crate::terrain::family::default_terrain_families;
use crate::terrain::generation::water_class::WaterClass;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::{Chunk, ChunkCellMatrix};
use crate::terrain::world_scale_contract::CHUNK_TILES_SIM;

use super::dam_faces::DamOps;
use super::gauge::GaugeBook;
use super::rain::{sample_weather_rain_system, SoilClass};
use super::sources::BASELINE_WATER_MIN_M;
use super::surface_water::{SurfaceWaterField, SurfaceWaterMode, WaterAdvance, FAR_FIELD_MIN_DT_S};
use super::{BarrierControlBook, BarrierControlIntent, SlowDomainTimeSkip, WorldStaticWaterDepth};

/// Most 0.2 s water ticks one frame runs; the rest wait in the backlog for the next frames.
pub const MAX_WATER_STEPS_PER_FRAME: u32 = 8;
/// After a hitchy/stally wall frame, only one tick â€” avoids stacking `upd_water_solver` cost on
/// the recovery frame (T-16 / outside_main stalls). The skipped ticks are carried, not folded.
pub const MAX_WATER_STEPS_AFTER_HITCH: u32 = 1;
/// Backlog (ticks) past which water folds the whole backlog into CFL-sized steps (sim speed far
/// above the frame rate). At or below it every tick is its own `advance(0.2)`, so the water at a
/// given sim time does not depend on the frame rate or on hitches (PH-1). 4 ticks = 0.8 s of sim
/// per frame: exact up to ~24x at 30 fps, ~48x at 60 fps (the 1x vs 10x contract with margin).
pub const WATER_BACKLOG_FOLD_TICKS: u64 = 4;
/// Real-time water tick (sim microseconds). The sim clock steps whole seconds, so water stepped on
/// it moved once a second at 1x (clunky); 0.2 s is about the solver's own sub-step at reservoir
/// depth, so the cost stays the same while water visibly moves 5x as often.
pub const WATER_TICK_MICROS: u64 = 200_000;
/// Longest sim span one `advance` call covers in real-time mode (s).
pub const WATER_MAX_ADVANCE_S: f32 = 4.0;
/// Wall time (ms) water may spend in one frame. During a flood surge at high sim speed the kernel
/// sub-steps finely: a dam breach at x30 cost ~250 ms a frame and froze the game. The clock steps
/// only the sim time this budget pays for (by the measured cost), carries the rest, and drops what
/// is past [`WATER_MAX_BACKLOG_MICROS`].
pub const WATER_FOLD_BUDGET_MS: f32 = 16.0;
/// Cost is measured only on frames that step at least this much water (s). A 0.2 s step is
/// mostly `advance`'s fixed cost: measured there, a calm river at x30 read ~35 ms per sim second,
/// the budget paid one 0.2 s step a frame, and water ran at a fifth of the sim clock (a new
/// reservoir filled at ~200 of 1092 m3/s). Folded calls measure the per-second cost that grows
/// in a flood.
pub const WATER_COST_MEASURE_MIN_S: f32 = 1.0;
/// Per-frame ease of an unmeasured cost estimate back toward cheap, so a throttle that only runs
/// small steps (which are not measured) lets go and measures again.
pub const WATER_COST_DECAY: f32 = 0.9;

/// Water work one frame takes on (ms) while a 0.2 s step that costs more than this is spread over the
/// frames until the next one is due. With more than one step waiting nothing is spread.
pub const WATER_SPREAD_MS: f32 = 10.0;

/// Sim-time accumulator of the real-time water clock.
#[derive(Default)]
pub struct WaterClock {
    last_micros: Option<u64>,
    acc_micros: u64,
    /// Measured wall cost (ms) of one sim second of water, smoothed; 0 = not measured yet.
    ms_per_sim_s: f32,
    /// A step whose sub-steps are spread over frames.
    under_way: Option<WaterAdvance>,
    /// Wall cost (ms) of the last single 0.2 s step.
    step_ms: f32,
}

/// Run the sub-steps of `step` that fit in [`WATER_SPREAD_MS`] (at least one) with `spent` ms already
/// used this frame, or all of them when `all`. Closes the step once they are done and there is time
/// left; true when it did.
fn run_spread(
    field: &mut SurfaceWaterField,
    clock: &mut WaterClock,
    mut step: WaterAdvance,
    mut spent: f32,
    all: bool,
) -> bool {
    while step.left() > 0 {
        let before = step.ms();
        field.run_advance(&mut step);
        let cost = step.ms() - before;
        spent += cost;
        if !all && spent + cost > WATER_SPREAD_MS {
            clock.under_way = Some(step);
            return false;
        }
    }
    field.finish_advance(step);
    clock.step_ms = field.solver_ms;
    clock.ms_per_sim_s =
        next_water_cost(clock.ms_per_sim_s, clock.step_ms, WATER_TICK_MICROS as f32 / 1_000_000.0);
    true
}

/// Most water backlog (sim µs) carried past a frame. Beyond it the water clock drops time: water
/// runs slower than the sim clock while a flood costs more than the frame can pay (the sim keeps
/// its speed and the game keeps drawing, instead of freezing on catch-up).
pub const WATER_MAX_BACKLOG_MICROS: u64 = 2_000_000;

/// Next cost estimate (ms per sim second) after a frame that stepped `stepped_s` of water in `ms`.
/// Rises at once on a measured surge, eases down on cheaper measured frames, decays toward 0
/// (unthrottled) on frames too small to measure.
#[must_use]
pub fn next_water_cost(prev: f32, ms: f32, stepped_s: f32) -> f32 {
    if stepped_s < WATER_COST_MEASURE_MIN_S {
        return prev * WATER_COST_DECAY;
    }
    let now_cost = ms / stepped_s;
    if prev <= 0.0 || now_cost > prev { now_cost } else { prev * 0.8 + now_cost * 0.2 }
}

/// Ticks of water that fit `budget_ms` at `ms_per_sim_s` (at least one; all when unmeasured).
#[must_use]
pub fn water_ticks_in_budget(ticks: u64, ms_per_sim_s: f32, budget_ms: f32) -> u64 {
    if ticks == 0 || ms_per_sim_s <= 0.0 {
        return ticks;
    }
    let tick_s = WATER_TICK_MICROS as f32 / 1_000_000.0;
    let fit = (budget_ms / (ms_per_sim_s * tick_s)).floor() as u64;
    fit.clamp(1, ticks)
}

/// Scene overrides of the river sources. Rivers get their water from the world (`sources.rs`: each
/// headwater cell injects its channel's baseflow); a scene that needs a fixed river pins it here.
#[derive(Resource, Debug, Clone, Default)]
pub struct SurfaceWaterBaseflow {
    /// Pinned total river inflow (m3/s), shared over the sources by cross-section. 0 = every
    /// source carries its own channel's discharge.
    pub inflow_m3s: f32,
    pub min_release_m3s: f32,
}

#[derive(Resource, Debug, Default)]
pub struct SurfaceWaterSeedLatch {
    pub seeded: bool,
    /// `WorldStaticWaterDepth::stamp` the field was seeded from (a changed stamp = new world).
    pub stamp: u64,
}

/// What the world gives the water field per map cell: the bed (metres), standing-water flag, and
/// the soil (class + resting moisture) the rain falls on.
struct WorldSample {
    bed: Vec<f32>,
    standing: Vec<bool>,
    /// Sea cells (levelled to the world water line; lakes level to their own outlet).
    ocean: Vec<bool>,
    soil: Vec<SoilClass>,
    moisture: Vec<f32>,
}

/// Sample the chunk matrices into a [`WorldSample`]. `None` until every chunk of the `width` x
/// `height` world is present: a partial bed would seed holes.
fn sample_world_bed(
    chunks: &Query<(&Chunk, &ChunkCellMatrix)>,
    width: u32,
    height: u32,
    elevation_range_m: f32,
) -> Option<WorldSample> {
    let edge = CHUNK_TILES_SIM;
    let (cnx, cnz) = (width.div_ceil(edge), height.div_ceil(edge));
    let mut covered = vec![false; (cnx * cnz) as usize];
    let mut have = 0_usize;
    for (chunk, matrix) in chunks.iter() {
        let (c, sx, sy) = (chunk.coord, matrix.size.x, matrix.size.y);
        if sx == 0 || sy == 0 || c.x < 0 || c.y < 0 || c.x as u32 >= cnx || c.y as u32 >= cnz {
            continue;
        }
        let slot = &mut covered[(c.y as u32 * cnx + c.x as u32) as usize];
        if !*slot {
            *slot = true;
            have += 1;
        }
    }
    if have < covered.len() {
        return None;
    }
    let n = (width as usize) * (height as usize);
    let family_soil: Vec<SoilClass> = default_terrain_families()
        .families
        .iter()
        .map(|f| SoilClass::from_family_name(&f.name))
        .collect();
    let mut sample = WorldSample {
        bed: vec![0.0_f32; n],
        standing: vec![false; n],
        ocean: vec![false; n],
        soil: vec![SoilClass::default(); n],
        moisture: vec![0.45_f32; n],
    };
    for (chunk, matrix) in chunks.iter() {
        let origin = chunk.coord * edge as i32;
        for ly in 0..matrix.size.y {
            for lx in 0..matrix.size.x {
                let (wx, wz) = (origin.x + lx as i32, origin.y + ly as i32);
                if wx < 0 || wz < 0 || wx as u32 >= width || wz as u32 >= height {
                    continue;
                }
                let i = (wz as usize) * (width as usize) + wx as usize;
                let m = matrix.idx(lx, ly);
                // Normalized 0..1 -> metres via the world's height range (CLOSE-W3).
                sample.bed[i] = matrix.elevation[m] * elevation_range_m;
                sample.standing[i] = matrix.water.get(m).is_some_and(|c| c.is_standing());
                sample.ocean[i] = matrix.water.get(m).is_some_and(|c| *c == WaterClass::Ocean);
                if let Some(c) = matrix.family.get(m).and_then(|f| family_soil.get(f.0 as usize)) {
                    sample.soil[i] = *c;
                }
                if let Some(mo) = matrix.moisture.get(m) {
                    sample.moisture[i] = *mo;
                }
            }
        }
    }
    Some(sample)
}

/// Give the field its sources from the world: headwater cells of the river channels and the soil
/// the rain falls on. The channel mask is the baseline water that is not standing (lake / sea).
fn install_world_sources(field: &mut SurfaceWaterField, sample: &WorldSample, baseflow: &SurfaceWaterBaseflow) {
    let river: Vec<bool> = (0..field.cell_count())
        .map(|i| !sample.standing[i] && field.ref_depth_m.get(i).is_some_and(|d| *d > BASELINE_WATER_MIN_M))
        .collect();
    field.derive_river_sources(&river);
    log_river_source_blocks(field);
    apply_baseflow(field, baseflow);
    field.set_soil(&sample.soil, &sample.moisture);
}

/// Pin (or release) the river inflow, then size the outlet flow and minimum release from the
/// inflow the field really gets. Unpinned, each channel carries its own baseflow, and a scene
/// that sets no minimum release keeps a tenth of the river flowing past a dam.
fn apply_baseflow(field: &mut SurfaceWaterField, baseflow: &SurfaceWaterBaseflow) {
    let q = baseflow.inflow_m3s;
    field.pin_river_inflow((q > 0.0).then_some(q));
    field.outlet_flow_m3s = field.inflow_m3s;
    field.hydraulics.min_release_m3s = if baseflow.min_release_m3s > 0.0 {
        baseflow.min_release_m3s
    } else {
        DEFAULT_MIN_RELEASE_FRAC * field.inflow_m3s
    };
}

/// Where the derived river sources sit: counts and discharge per 1/8-map block (attribution).
fn log_river_source_blocks(field: &SurfaceWaterField) {
    let (w, h) = (field.width.max(1), field.height.max(1));
    let mut blocks: std::collections::BTreeMap<(u32, u32), (u32, f32)> = Default::default();
    for s in field.river_sources() {
        let (x, z) = (s.cell % w, s.cell / w);
        let e = blocks.entry((x * 8 / w, z * 8 / h)).or_default();
        e.0 += 1;
        e.1 += s.derived_m3s;
    }
    let total: f32 = field.river_sources().iter().map(|s| s.derived_m3s).sum();
    let mut rows: Vec<_> = blocks.into_iter().collect();
    rows.sort_by(|a, b| b.1 .1.total_cmp(&a.1 .1));
    let top: Vec<String> = rows
        .iter()
        .take(12)
        .map(|((bx, bz), (n, q))| format!("({bx},{bz}) n={n} q={q:.0}"))
        .collect();
    info!(
        target: "water::sources",
        "river sources: {} cells, derived {total:.0} m3/s; by 1/8-map block (x,z): {}",
        field.river_sources().len(),
        top.join(" | ")
    );
}

/// Share of the river inflow a dam keeps releasing when the scene sets no minimum.
const DEFAULT_MIN_RELEASE_FRAC: f32 = 0.1;

/// Allocate the map field once the world exists (and again when the world changes).
pub fn seed_surface_water_system(
    mut latch: ResMut<SurfaceWaterSeedLatch>,
    mut field: ResMut<SurfaceWaterField>,
    chunks: Query<(&Chunk, &ChunkCellMatrix)>,
    static_depth: Option<Res<WorldStaticWaterDepth>>,
    params: Option<Res<WorldGenParams>>,
    baseflow: Res<SurfaceWaterBaseflow>,
) {
    let st = static_depth.as_deref().filter(|s| s.width > 0 && s.height > 0);
    let stale = st.is_some_and(|s| latch.stamp != s.stamp);
    if field.wired && latch.seeded && !stale {
        // Config follows the baseflow resource; a loaded field regains its baseline and sources.
        if baseflow.is_changed() {
            apply_baseflow(&mut field, &baseflow);
        }
        if field.ref_depth_m.len() != field.cell_count() {
            if let Some(st) = st {
                field.ref_depth_m = vec![0.0; field.cell_count()];
                for lz in 0..field.height {
                    for lx in 0..field.width {
                        let d = st.depth_at_world(field.origin_x + lx as i32, field.origin_z + lz as i32);
                        if let Some(d) = d.filter(|d| *d > 0.05) {
                            let i = field.idx(lx, lz);
                            field.ref_depth_m[i] = d;
                        }
                    }
                }
            }
        }
        if field.river_sources_stale() && field.ref_depth_m.len() == field.cell_count() {
            let range_m = params
                .as_deref()
                .map_or(crate::terrain::world_scale_contract::DEFAULT_ELEVATION_RANGE_M, |p| p.elevation_range_m);
            if let Some(sample) = sample_world_bed(&chunks, field.width, field.height, range_m) {
                install_world_sources(&mut field, &sample, &baseflow);
            }
        }
        return;
    }

    let (width, height) = match (st, params.as_deref()) {
        (Some(s), _) => (s.width, s.height),
        (None, Some(p)) => (p.width, p.height),
        (None, None) => return,
    };
    if width == 0 || height == 0 {
        return;
    }
    let range_m = params
        .as_deref()
        .map_or(crate::terrain::world_scale_contract::DEFAULT_ELEVATION_RANGE_M, |p| p.elevation_range_m);
    // Not every chunk exists yet (world still generating): wait, never seed a partial bed.
    let Some(sample) = sample_world_bed(&chunks, width, height, range_m) else {
        return;
    };

    field.allocate(0, 0, width, height, sample.bed.clone(), 0.0);
    field.mode = SurfaceWaterMode::VirtualPipes;

    // CLOSE-W3 one water: start from the world's static water (the river the world drew).
    let static_wet = st.map_or(0, |s| field.seed_from_static_depth(s));
    // Standing water starts at rest: the sea at the world water line, each lake at its outlet.
    let leveled = params.as_deref().map_or(0, |p| {
        field.seed_standing_water(&sample.standing, &sample.ocean, p.biome_tuning.shallow_water_height_max * range_m)
    });
    field.recompute_mass();
    install_world_sources(&mut field, &sample, &baseflow);
    latch.seeded = true;
    latch.stamp = st.map_or(0, |s| s.stamp);

    info!(
        target: "water::solver",
        "SurfaceWaterField map {width}x{height} static_wet={static_wet} leveled_standing={leveled} river_sources={} inflow={:.1} m3/s",
        field.river_sources().len(),
        field.inflow_m3s
    );
}

pub fn step_surface_water_system(
    mut field: ResMut<SurfaceWaterField>,
    control: Res<BarrierControlIntent>,
    book: Res<BarrierControlBook>,
    skip: Res<SlowDomainTimeSkip>,
    clock: Res<SimStepClock>,
    sim_time: Res<crate::systems::sim_control::SimTimeMicros>,
    hitch: Option<Res<crate::render::FrameHitchLog>>,
    mut water_clock: Local<WaterClock>,
) {
    // Real-time water runs on its own 0.2 s tick of sim time (paused = sim time stands = no
    // motion); the time-skip far field still rides whole sim steps.
    let now = sim_time.0;
    let elapsed = match water_clock.last_micros {
        Some(prev) if now >= prev => now - prev,
        _ => 0,
    };
    water_clock.last_micros = Some(now);
    if !field.wired {
        water_clock.acc_micros = 0;
        water_clock.under_way = None;
        return;
    }
    water_clock.acc_micros = water_clock.acc_micros.saturating_add(elapsed);
    let ticks = water_clock.acc_micros / WATER_TICK_MICROS;
    // A step under way goes on first (sim time running); it is done before the next one begins.
    if elapsed > 0 {
        if let Some(step) = water_clock.under_way.take_if(|s| field.owns_advance(s)) {
            let _perf = crate::render::PerfScope::new("upd_water_solver");
            // The field counts as changed once the step is done, not at every part of it.
            let all = ticks > 0 || clock.due > 0 && skip.enabled;
            if run_spread(field.bypass_change_detection(), &mut water_clock, step, 0.0, all) {
                field.set_changed();
            }
            if ticks == 0 {
                return;
            }
        }
        water_clock.under_way = None;
    }
    if ticks == 0 && clock.due == 0 {
        return;
    }
    // Hitch attribution (measurement only; `HITCH_MS=<ms>` reports the top scopes per slow frame).
    let _perf = crate::render::PerfScope::new("upd_water_solver");
    let t0 = std::time::Instant::now();

    // Every dam runs on its own control: the owner's entry in the book, else the global intent
    // (scenario rows without a dam site).
    let fallback = DamOps::from(&*control);
    field.bypass_change_detection().set_dam_ops(|owner| owner.and_then(|e| book.get(e)).unwrap_or(fallback));

    // Time skip rides the sim clock like `SlowDomainElapsedSecs` (ecology): each due sim step
    // advances the reservoir by `dt_slow_secs` (OP-12). Only then may a shut-in dam's reservoir
    // window be filled by the level pool; the rest of the map keeps stepping in 2D (capped dt).
    let skip_dt = skip.dt_slow_secs.max(1) as f32 * clock.due as f32;
    let far_field =
        clock.due > 0 && skip.enabled && skip_dt >= FAR_FIELD_MIN_DT_S && field.far_field_eligible();
    field.bypass_change_detection().mode = if far_field { SurfaceWaterMode::LevelPool } else { SurfaceWaterMode::VirtualPipes };
    let step_cap = hitch_water_step_cap(hitch.as_deref());
    if far_field {
        water_clock.acc_micros = 0;
        field.advance(skip_dt);
    } else if ticks > 0 {
        // Real-time water, PH-1: while the backlog fits one frame's budget, one `advance` per
        // 0.2 s tick, in order, so the same sim time gives the same water at any frame rate (a
        // hitch frame runs `step_cap` of them and carries the rest). A bigger backlog means sim
        // speed far above the frame rate: per-tick calls would pay `advance`'s fixed cost (tile
        // refresh, settle, mass, pool sync) per 0.2 s and sub-step below the wave CFL for nothing,
        // so it folds into calls of at most `WATER_MAX_ADVANCE_S` (the kernel sub-steps by CFL).
        let tick_s = WATER_TICK_MICROS as f32 / 1_000_000.0;
        // Only what the frame's budget pays for, by the measured cost of water right now.
        let ticks = water_ticks_in_budget(ticks, water_clock.ms_per_sim_s, WATER_FOLD_BUDGET_MS);
        let stepped_s;
        if ticks <= WATER_BACKLOG_FOLD_TICKS {
            let run = ticks.min(u64::from(step_cap));
            if ticks == 1 && run == 1 && water_clock.step_ms > WATER_SPREAD_MS {
                water_clock.acc_micros -= WATER_TICK_MICROS;
                let raw = field.bypass_change_detection();
                let step = raw.begin_advance(tick_s);
                let spent = step.ms();
                if run_spread(raw, &mut water_clock, step, spent, false) {
                    field.set_changed();
                }
                return;
            }
            water_clock.acc_micros -= run * WATER_TICK_MICROS;
            for _ in 0..run {
                field.advance(tick_s);
            }
            water_clock.step_ms = field.solver_ms;
            stepped_s = run as f32 * tick_s;
        } else {
            // Calls of at most `WATER_MAX_ADVANCE_S` each, up to `step_cap` of them.
            let sim_secs = ticks as f32 * tick_s;
            let needed = (sim_secs / WATER_MAX_ADVANCE_S).ceil().max(1.0) as u64;
            let per_call_micros = (ticks * WATER_TICK_MICROS) / needed;
            let per_call = per_call_micros as f32 / 1_000_000.0;
            let n = needed.min(u64::from(step_cap));
            let mut done = 0.0;
            for _ in 0..n {
                water_clock.acc_micros -= per_call_micros;
                field.advance(per_call);
                done += per_call;
            }
            stepped_s = done;
        }
        let ms = t0.elapsed().as_secs_f32() * 1000.0;
        water_clock.ms_per_sim_s = next_water_cost(water_clock.ms_per_sim_s, ms, stepped_s);
        water_clock.acc_micros = water_clock.acc_micros.min(WATER_MAX_BACKLOG_MICROS);
    } else {
        return;
    }
    field.solver_ms = t0.elapsed().as_secs_f32() * 1000.0;
}

#[inline]
fn hitch_water_step_cap(hitch: Option<&crate::render::FrameHitchLog>) -> u32 {
    let Some(h) = hitch else {
        return MAX_WATER_STEPS_PER_FRAME;
    };
    // Prior wall frame was a hitch/stall â†’ bound catch-up cost on this frame.
    if h.this_frame.is_some() || h.last_frame_ms >= crate::render::STALL_MS * 0.5 {
        MAX_WATER_STEPS_AFTER_HITCH
    } else {
        MAX_WATER_STEPS_PER_FRAME
    }
}

pub fn publish_gauges_from_solver_system(
    field: Option<Res<SurfaceWaterField>>,
    gauges: Option<ResMut<GaugeBook>>,
) {
    let (Some(field), Some(mut gauges)) = (field, gauges) else {
        return;
    };
    if !field.wired || gauges.sites.is_empty() {
        return;
    }
    let sites: Vec<(i32, i32, u32)> = gauges
        .sites
        .iter()
        .map(|s| (s.tile.x, s.tile.y, s.cross_section_half_tiles))
        .collect();
    for (i, (x, z, half)) in sites.into_iter().enumerate() {
        let (q, stage, vel) = field.gauge_discharge(x, z, half);
        if let Some(r) = gauges.readings.get_mut(i) {
            r.discharge_m3s = q;
            r.flux_m3s = field.gauge_flux_m3s(x, z, half);
            r.stage_m = stage;
            r.velocity_mps = vel;
        }
    }
}

pub struct SurfaceWaterSolverPlugin;

impl Plugin for SurfaceWaterSolverPlugin {
    fn build(&self, app: &mut App) {
        crate::systems::sim_control::ensure_sim_step_clock(app);
        app.init_resource::<SurfaceWaterField>()
            .init_resource::<SurfaceWaterSeedLatch>()
            .init_resource::<SurfaceWaterBaseflow>()
            .register_type::<SurfaceWaterField>()
            .add_systems(
                Update,
                (
                    seed_surface_water_system,
                    sample_weather_rain_system.after(seed_surface_water_system),
                    step_surface_water_system
                        .after(sample_weather_rain_system)
                        .after(SimControlSystemSet::AdvanceSimTick),
                    publish_gauges_from_solver_system.after(step_surface_water_system),
                ),
            );
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn water_steps_only_what_the_frame_budget_pays_for() {
        // Unmeasured: everything due. Cheap water: everything. Flood (200 ms per sim second):
        // 10 ms buys 0.05 s, so one tick (the floor).
        assert_eq!(water_ticks_in_budget(6, 0.0, 10.0), 6);
        assert_eq!(water_ticks_in_budget(6, 2.0, 10.0), 6);
        assert_eq!(water_ticks_in_budget(6, 200.0, 10.0), 1);
        assert_eq!(water_ticks_in_budget(20, 10.0, 10.0), 5);
    }

    /// The x30 calm-river lock: small steps cost mostly fixed overhead and must not set the
    /// throttle, or water runs at a fifth of the sim clock. A stale high estimate lets go; a
    /// measured flood surge still throttles at once.
    #[test]
    fn small_water_steps_do_not_lock_the_throttle() {
        // One 0.2 s step costing 7 ms is not a measurement: the estimate decays.
        let mut c = 35.0;
        for _ in 0..40 {
            c = next_water_cost(c, 7.0, 0.2);
        }
        assert!(c < 1.0, "{c}");
        // A x30 frame (5 ticks) is then paid in full.
        assert_eq!(water_ticks_in_budget(5, c, WATER_FOLD_BUDGET_MS), 5);
        // A breach frame: 4 s of water costing 250 ms throttles at once.
        let c = next_water_cost(c, 250.0, 4.0);
        assert!(water_ticks_in_budget(20, c, WATER_FOLD_BUDGET_MS) < 20);
    }

    use super::*;
    use bevy::math::UVec2;

    /// A chunk whose ground falls toward z = 0 by `fall_per_tile` (normalized height per tile).
    fn chunk(app: &mut App, x: i32, y: i32, elevation: f32) {
        let mut m = ChunkCellMatrix::new(UVec2::splat(CHUNK_TILES_SIM));
        let edge = CHUNK_TILES_SIM;
        for ly in 0..edge {
            for lx in 0..edge {
                let wz = y as u32 * edge + ly;
                let i = m.idx(lx, ly);
                m.elevation[i] = elevation + wz as f32 * 2.0e-4;
            }
        }
        app.world_mut().spawn((Chunk { coord: IVec2::new(x, y) }, m));
    }

    fn app_64() -> App {
        let mut app = App::new();
        let params = WorldGenParams { width: 64, height: 64, ..Default::default() };
        let mut st = WorldStaticWaterDepth { width: 64, height: 64, depth_m: vec![0.0; 64 * 64], stamp: 1 };
        for z in 0..64 {
            for x in 30..34 {
                st.depth_m[z * 64 + x] = 2.5;
            }
        }
        app.insert_resource(params)
            .insert_resource(st)
            .init_resource::<SurfaceWaterField>()
            .init_resource::<SurfaceWaterSeedLatch>()
            .insert_resource(SurfaceWaterBaseflow { inflow_m3s: 120.0, min_release_m3s: 12.0 })
            .add_systems(Update, seed_surface_water_system);
        app
    }

    /// The map field waits for the whole world, then takes its bed from the chunks and its water
    /// from the static grid; the river that enters at the upstream edge is sourced there.
    #[test]
    fn the_map_field_waits_for_every_chunk_then_seeds_from_the_world() {
        let mut app = app_64();
        for (x, y) in [(0, 0), (1, 0), (0, 1)] {
            chunk(&mut app, x, y, 0.5);
        }
        app.update();
        assert!(!app.world().resource::<SurfaceWaterField>().wired, "3 of 4 chunks: no partial bed");
        chunk(&mut app, 1, 1, 0.5);
        app.update();
        let f = app.world().resource::<SurfaceWaterField>();
        assert!(f.wired && (f.width, f.height) == (64, 64) && (f.origin_x, f.origin_z) == (0, 0));
        let range = WorldGenParams::default().elevation_range_m;
        assert!((f.bed_m[0] - 0.5 * range).abs() < 1e-3, "bed from the chunk elevation, no fallback");
        assert!((f.depth_m[f.idx(31, 10)] - 2.5).abs() < 1e-6, "static river depth seeded");
        assert_eq!(f.inflow_m3s, 120.0, "the scene's pin is shared over the river's headwater cells");
        assert_eq!(f.river_sources().len(), 4, "the 4-wide river that enters at the upstream edge");
        assert!(f.river_sources().iter().all(|s| s.cell / 64 == 63));
        // Changing world (new static stamp) seeds the field again.
        app.world_mut().resource_mut::<WorldStaticWaterDepth>().stamp = 2;
        app.world_mut().resource_mut::<SurfaceWaterField>().depth_m[0] = 9.0;
        app.update();
        assert_eq!(app.world().resource::<SurfaceWaterField>().depth_m[0], 0.0, "reseeded for the new world");
    }

    /// Each dam in the field runs on the entry its owner published; a dam with none follows the
    /// global intent.
    #[test]
    fn each_dam_takes_its_own_control_from_the_book() {
        use super::super::DamOps;
        let mut app = app_64();
        for y in 0..2 {
            for x in 0..2 {
                chunk(&mut app, x, y, 0.5);
            }
        }
        app.init_resource::<BarrierControlIntent>()
            .init_resource::<BarrierControlBook>()
            .init_resource::<SlowDomainTimeSkip>()
            .init_resource::<SimStepClock>()
            .init_resource::<crate::systems::sim_control::SimTimeMicros>()
            .add_systems(Update, step_surface_water_system.after(seed_surface_water_system));
        app.update(); // seed
        let (a, b, c) = (
            Entity::from_bits(1 << 32 | 7),
            Entity::from_bits(1 << 32 | 8),
            Entity::from_bits(1 << 32 | 9),
        );
        let row = |x0: i32, x1: i32, z: i32| -> Vec<IVec2> { (x0..x1).map(|x| IVec2::new(x, z)).collect() };
        {
            let mut f = app.world_mut().resource_mut::<SurfaceWaterField>();
            f.install_barrier_tiles_for(&row(5, 15, 20), 10.0, Some(a));
            f.install_barrier_tiles_for(&row(40, 50, 40), 10.0, Some(b));
            f.install_barrier_tiles_for(&row(5, 15, 50), 10.0, Some(c));
        }
        let ops_a = DamOps { gate_open01: 0.9, outlet_open01: 0.1, ..DamOps::default() };
        let ops_b = DamOps { outlet_open01: 0.6, turbine_m3s: 12.0, ..DamOps::default() };
        {
            let mut book = app.world_mut().resource_mut::<BarrierControlBook>();
            book.set(a, ops_a);
            book.set(b, ops_b);
        }
        app.world_mut().resource_mut::<BarrierControlIntent>().outlet_open01 = 0.25;
        app.world_mut().resource_mut::<SimStepClock>().due = 1;
        app.world_mut().resource_mut::<crate::systems::sim_control::SimTimeMicros>().0 += 1_000_000;
        app.update();
        let f = app.world().resource::<SurfaceWaterField>();
        assert_eq!(f.dam_ops(0), Some(ops_a));
        assert_eq!(f.dam_ops(1), Some(ops_b));
        let fallback = f.dam_ops(2).unwrap();
        assert_eq!((fallback.outlet_open01, fallback.gate_open01), (0.25, 0.0), "no entry: the global intent");
    }

    /// The solver runs on the sim clock: no due step (pause / between steps) = no water motion.
    #[test]
    fn the_solver_steps_only_when_the_sim_clock_is_due() {
        let mut app = app_64();
        for y in 0..2 {
            for x in 0..2 {
                chunk(&mut app, x, y, 0.5);
            }
        }
        app.init_resource::<BarrierControlIntent>()
            .init_resource::<BarrierControlBook>()
            .init_resource::<SlowDomainTimeSkip>()
            .init_resource::<SimStepClock>()
            .init_resource::<crate::systems::sim_control::SimTimeMicros>()
            .add_systems(Update, step_surface_water_system.after(seed_surface_water_system));
        app.update(); // seed (clock.due == 0: nothing steps)
        let moved = |app: &App| app.world().resource::<SurfaceWaterField>().solver_ms;
        assert_eq!(moved(&app), 0.0);
        app.world_mut().resource_mut::<SimStepClock>().due = 1;
        app.world_mut().resource_mut::<crate::systems::sim_control::SimTimeMicros>().0 += 1_000_000;
        app.update();
        assert!(moved(&app) > 0.0, "a due sim step runs the solver");
        let t = app.world().resource::<SurfaceWaterField>().tile_stats();
        assert!(t.1 > 0 && t.1 < t.0, "only the river's tiles ran: {t:?}");
    }

    /// PH-1: the water at a given sim time does not depend on how frames slice it. Fifteen 0.2 s
    /// frames and six uneven frames up to the 0.8 s budget leave the same field, bit for bit.
    #[test]
    fn water_at_a_sim_time_is_the_same_at_any_frame_rate() {
        let run = |frames: &[u64]| -> Vec<f32> {
            let mut app = app_64();
            for y in 0..2 {
                for x in 0..2 {
                    chunk(&mut app, x, y, 0.5);
                }
            }
            app.init_resource::<BarrierControlIntent>()
                .init_resource::<BarrierControlBook>()
                .init_resource::<SlowDomainTimeSkip>()
                .init_resource::<SimStepClock>()
                .init_resource::<crate::systems::sim_control::SimTimeMicros>()
                .add_systems(Update, step_surface_water_system.after(seed_surface_water_system));
            app.update(); // seed
            for &us in frames {
                app.world_mut().resource_mut::<crate::systems::sim_control::SimTimeMicros>().0 += us;
                app.update();
            }
            app.world().resource::<SurfaceWaterField>().depth_m.clone()
        };
        let fine = run(&[200_000; 15]);
        let coarse = run(&[600_000, 600_000, 800_000, 400_000, 300_000, 300_000]);
        let seed = {
            let mut app = app_64();
            for y in 0..2 {
                for x in 0..2 {
                    chunk(&mut app, x, y, 0.5);
                }
            }
            app.update();
            app.world().resource::<SurfaceWaterField>().depth_m.clone()
        };
        assert_ne!(fine, seed, "the water moved");
        assert_eq!(fine, coarse, "same sim time, same water, whatever the frames");
    }
}
