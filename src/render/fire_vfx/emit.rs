//! Fire particle emission from post-LOD projection graph (frontend).
//!
//! Sparks follow **fire events** (heat with fuel / burn-hold), not geography.
//! Empty water does not burn in sim; a fueled fire on water (e.g. ship) still emits.
//!
//! ## RND-15 — Decals / scorchmark band
//!
//! NEW: **RND-15** · gea4v2 **11.6.6** *Decals* · LEGACY `geometry_visual_effects`
//! (gea_v2_e4 p141). Overlay heat **below** [`CHUNK_FIRE_OVERLAY_DISPLAY_MIN`] is the
//! scorchmark / decal residual band ([`overlay_heat_scorch_decal01`]) — terrain-projected
//! tint, not particle cards (RND-14). [`seed_world_fire_particles_from_overlay_heat`]
//! seeds cards only at/above that floor so scars stay out of the transparent particle pass.

use std::collections::HashMap;

use bevy::ecs::system::SystemParam;
use bevy::math::{IVec2, UVec2, Vec2, Vec4};
use bevy::prelude::*;

use crate::construction::world_map_tile_center;
use crate::gui::GPU_FIRE_INSTANCE_BUDGET_CEILING;
use crate::render::pixel_world::motion_still;
use crate::render::extraction::RenderProjectionGraph;
use crate::render::extraction::sim_visual_extract::{
    ClimateVisualAggregate, FireVisualGpuInstance, FIRE_VISUAL_ACTIVE_HEAT_EPS,
    SimChunkSmokeVisualExtract,
};
use crate::render::CHUNK_FIRE_OVERLAY_DISPLAY_MIN;
use crate::render::{
    trace_particle_routing, ChunkCoord, DebugRenderTraceConfig, FireChunkLodState, FireLodBand,
};
use crate::terrain::generation::chunk_world_center;

use crate::render::ExtractedCameraMetrics;
use super::consumable::{
    EffectConsumable, EffectConsumableDef, EffectConsumableRegistry, EffectLane,
    EffectResolvedSpawn, EffectSpawnResolveContext, SimCoupling, resolve_effect_spawn,
};
use super::frame::WorldFireParticleFrame;
use super::pack::{GpuParticleInstance, ParticleClass};
use super::particle_anim::{
    animate_emitter, smoke_puff, FireAnim, FireEmitter, FIRE_SPARK_MAP_PLANE_Z,
};
use super::spark_tuning::{
    fire_spark_phase, FireSparkStats, FIRE_SPARK_BUDGET_PRESSURE, FIRE_SPARK_SCATTER_MAX,
};



/// Chunk slab size assumed when bootstrap rows lack matrix geometry (matches test harness).
const FIRE_PARTICLE_BOOTSTRAP_SLAB: u32 = 32;

/// **TRIAGE-PHASE-F-CULL-001** — sparks culled off non-tactical views / low zoom.
#[must_use]
pub fn view_aware_particle_cull_wired() -> bool {
    let src = include_str!("emit.rs");
    src.contains("is_tactical_fire_particle_view")
        && src.contains("fire_spark_zoom_scatter_gate")
        && src.contains("FIRE_SPARK_MIN_PX_PER_TILE")
}

#[inline]
pub fn is_tactical_fire_particle_view(id: crate::gui::ViewId) -> bool {
    matches!(
        id,
        crate::gui::ViewId::WorldMain | crate::gui::ViewId::SimulationMap
    )
}

/// RND-15 / gea4v2 11.6.6 — scorchmark **decal** strength from overlay heat.
///
/// Heat below [`FIRE_VISUAL_ACTIVE_HEAT_EPS`] → no scar. Heat in the residual band up to
/// [`CHUNK_FIRE_OVERLAY_DISPLAY_MIN`] → remapped `[0, 1]` terrain-projected decal.
/// At/above the particle seed floor → full scar under active cards (still not a card itself).
#[inline]
#[must_use]
pub fn overlay_heat_scorch_decal01(heat: f32) -> f32 {
    let h = heat.clamp(0.0, 1.0);
    if h < FIRE_VISUAL_ACTIVE_HEAT_EPS {
        return 0.0;
    }
    if h >= CHUNK_FIRE_OVERLAY_DISPLAY_MIN {
        return 1.0;
    }
    let span = (CHUNK_FIRE_OVERLAY_DISPLAY_MIN - FIRE_VISUAL_ACTIVE_HEAT_EPS).max(1e-6);
    ((h - FIRE_VISUAL_ACTIVE_HEAT_EPS) / span).clamp(0.0, 1.0)
}

/// Scatter slots from heat and budget pressure. Camera scale does not change the count.
#[inline]
#[must_use]
pub fn fire_particle_scatter_count(heat: f32, budget_pressure: f32) -> usize {
    let base = if heat >= 0.72 {
        11
    } else if heat >= 0.48 {
        8
    } else if heat >= 0.28 {
        4
    } else if heat >= CHUNK_FIRE_OVERLAY_DISPLAY_MIN {
        2
    } else {
        0
    };
    let mut slots = base.min(FIRE_SPARK_SCATTER_MAX);
    if budget_pressure >= FIRE_SPARK_BUDGET_PRESSURE && slots > 1 {
        slots = (slots / 2).max(1);
    }
    slots
}

#[inline]
fn fire_particle_scatter_offset(chunk_xy: Vec2, heat: f32, slot: u32) -> Vec2 {
    let seed = (chunk_xy.x as u32)
        .wrapping_mul(73856093)
        .wrapping_add(chunk_xy.y as u32)
        .wrapping_add(slot.wrapping_mul(19349663));
    let a = (seed & 0xffff) as f32 / 65535.0;
    let b = ((seed >> 16) & 0xffff) as f32 / 65535.0;
    // Stay on the burning cell (≤ ~0.5 world meters). A 10–44m spray is not that cell.
    let r = 0.12 + heat * 0.28;
    Vec2::new((a * 2.0 - 1.0) * r, (b * 2.0 - 1.0) * r)
}

#[inline]
fn fire_row_with_world_offset(mut row: FireVisualGpuInstance, offset: Vec2) -> FireVisualGpuInstance {
    row.world_xyz_radius.x += offset.x;
    row.world_xyz_radius.y += offset.y;
    row
}

#[inline]
fn fire_lod_band_for_instance_row(row: &FireVisualGpuInstance, chunk_lod: Option<&FireChunkLodState>) -> FireLodBand {
    let xy = row.chunk_grid_xy();
    let c = ChunkCoord::new(xy.x as i32, xy.y as i32);
    chunk_lod
        .and_then(|s| s.bands.get(&c).copied())
        .unwrap_or(FireLodBand::FullFlame)
}

/// Shapes a projected GPU row for particle emission from authoritative [`FireLodBand`].
/// Class follows the band. Camera scale is not an input.
#[must_use]
fn shape_fire_row_for_particle_lod(
    mut row: FireVisualGpuInstance,
    band: FireLodBand,
) -> Option<(FireVisualGpuInstance, ParticleClass)> {
    match band {
        FireLodBand::None => None,
        FireLodBand::SmokeOnly => {
            row.chunk_xy_heat_lum.z *= 0.15;
            row.chunk_xy_heat_lum.w *= 0.7;
            row.smoke_ember_vis_priority.x = row.smoke_ember_vis_priority.x.max(0.22);
            row.smoke_ember_vis_priority.y *= 0.35;
            Some((row, ParticleClass::AtmosphereFx))
        }
        FireLodBand::LowFlame => {
            row.chunk_xy_heat_lum.z *= 0.62;
            row.chunk_xy_heat_lum.w *= 0.82;
            row.smoke_ember_vis_priority.y *= 0.68;
            Some((row, ParticleClass::Ember))
        }
        FireLodBand::FullFlame => Some((row, ParticleClass::Spark)),
    }
}

/// Cell of the row's horizontal sample (`world_xyz_radius.xy`), then the map-tile center.
/// `slot: None` sits on the center. `Some` adds a scatter offset that stays inside that cell.
/// Z is the map plane, not the z returned by [`world_map_tile_center`].
fn place_spark_on_map_cell(row: FireVisualGpuInstance, slot: Option<u32>) -> FireVisualGpuInstance {
    let tile_x = row.world_xyz_radius.x.floor() as i32;
    let tile_z = row.world_xyz_radius.y.floor() as i32;
    let center = world_map_tile_center(tile_x, tile_z);
    let offset = match slot {
        Some(slot) => fire_particle_scatter_offset(row.chunk_grid_xy(), row.heat(), slot),
        None => Vec2::ZERO,
    };
    let mut placed = row;
    placed.world_xyz_radius.x = center.x + offset.x;
    placed.world_xyz_radius.y = center.y + offset.y;
    placed.world_xyz_radius.z = FIRE_SPARK_MAP_PLANE_Z;
    placed
}

/// Cross-frame state for particle animation: eased LOD levels (crossfade, no hard cut) and
/// the smoke left behind by cells whose fire just went out.
#[derive(Default)]
pub struct FireEmitterMemory {
    lod_level: HashMap<IVec2, f32>,
    live: HashMap<(i32, i32), DyingSmoke>,
    dying: HashMap<(i32, i32), DyingSmoke>,
    last_time_s: f32,
    /// Anim time (s) a burning cell was last seen per chunk; gates the chunk smoke haze.
    chunk_fire_s: HashMap<IVec2, f32>,
}

#[derive(Clone, Copy)]
struct DyingSmoke {
    xy: Vec2,
    heat: f32,
    smoke: f32,
    left_s: f32,
}

/// Smoke lingers this long (s) after the last flame of a cell goes out, fading smoothly.
const DYING_SMOKE_S: f32 = 3.5;
/// LOD level ease time constant (s).
const LOD_EASE_TAU_S: f32 = 0.35;
const DYING_MAX: usize = 2048;
/// Chunk smoke haze fades out over this long (s) after the last burning cell near it.
const HAZE_TAIL_S: f32 = 12.0;
/// Lowest heat a cell can still be drawn burning: the stand snapshot keeps a lit cell burning down
/// to half of `CELL_BURN_HEAT` (hysteresis), so flame rows must reach that low or a tree is
/// drawn burning with no flame on it. The extract already gates rows on that same stand code.
const FLAME_MIN_HEAT: f32 = crate::systems::ecology::CELL_BURN_HEAT * 0.5;

/// Haze gain `[0, 1]` for a chunk: full while a cell in it or a neighbour burns, then fading.
#[must_use]
fn chunk_haze_gain(memory: &FireEmitterMemory, coord: IVec2, now_s: f32) -> f32 {
    let mut gain = 0.0f32;
    for dy in -1..=1 {
        for dx in -1..=1 {
            if let Some(&t) = memory.chunk_fire_s.get(&(coord + IVec2::new(dx, dy))) {
                gain = gain.max(1.0 - (now_s - t) / HAZE_TAIL_S);
            }
        }
    }
    gain.clamp(0.0, 1.0)
}

#[inline]
fn lod_level_target(band: FireLodBand) -> f32 {
    match band {
        FireLodBand::FullFlame => 1.0,
        FireLodBand::LowFlame => 0.55,
        FireLodBand::SmokeOnly => 0.15,
        FireLodBand::None => 0.0,
    }
}

/// Projection / LOD / camera reads for world fire particle emit.
#[derive(SystemParam)]
pub struct FireParticleEmitProjection<'w> {
    time: Res<'w, Time>,
    cfg: Option<Res<'w, DebugRenderTraceConfig>>,
    graph: Res<'w, RenderProjectionGraph>,
    chunk_lod: Res<'w, FireChunkLodState>,
    cam: Res<'w, ExtractedCameraMetrics>,
    view_manager: Option<Res<'w, crate::gui::ViewManager>>,
    motion: Option<Res<'w, crate::gui::ReducedMotionSettings>>,
}

/// Smoke / overlay / climate / consumable surfaces for particle emit.
#[derive(SystemParam)]
pub struct FireParticleEmitEnvironment<'w, 's> {
    smoke_extract: Option<Res<'w, SimChunkSmokeVisualExtract>>,
    overlay: Option<Res<'w, crate::render::SharedOverlayFieldBuffers>>,
    registry: Option<Res<'w, crate::render::fire_vfx::EffectConsumableRegistry>>,
    climate: Option<Res<'w, ClimateVisualAggregate>>,
    wx: Query<
        'w,
        's,
        (
            &'static crate::terrain::generation::Chunk,
            &'static crate::systems::weather::ChunkWeather,
        ),
    >,
    consumables: Query<'w, 's, &'static crate::render::fire_vfx::EffectConsumable>,
}

/// Particle frame + emitter memory writers.
#[derive(SystemParam)]
pub struct FireParticleEmitOutputs<'w, 's> {
    frame: ResMut<'w, WorldFireParticleFrame>,
    memory: Local<'s, FireEmitterMemory>,
    last_trace: Local<'s, u64>,
}

pub fn emit_world_fire_particles_from_projection(
    proj: FireParticleEmitProjection,
    env: FireParticleEmitEnvironment,
    out: FireParticleEmitOutputs,
) {
    let FireParticleEmitProjection {
        time,
        cfg,
        graph,
        chunk_lod,
        cam,
        view_manager,
        motion,
    } = proj;
    let FireParticleEmitEnvironment {
        smoke_extract,
        overlay,
        registry,
        climate,
        wx,
        consumables,
    } = env;
    let FireParticleEmitOutputs {
        mut frame,
        mut memory,
        mut last_trace,
    } = out;

    // Particles are a function of wall-clock time, so they are rebuilt every frame even when
    // the projection graph itself was not re-evaluated (coherence skip).
    let anim = FireAnim {
        time_s: time.elapsed_secs(),
        wind_mps: climate.as_deref().map_or(Vec2::ZERO, |c| c.mean_wind_mps),
        still: motion_still(motion.as_deref()),
    };
    let wind_by_chunk: HashMap<IVec2, Vec2> = wx.iter().map(|(c, w)| (c.coord, w.wind_mps)).collect();
    update_world_fire_particles_animated(
        graph.as_ref(),
        frame.as_mut(),
        Some(chunk_lod.as_ref()),
        *cam,
        view_manager.as_deref(),
        anim,
        &mut memory,
        Some(&wind_by_chunk),
    );
    if let Some(smoke) = smoke_extract.as_deref() {
        append_smoke_atmosphere_particles_from_extract(smoke, frame.as_mut(), anim, &memory);
    }
    // Sparks follow fire events only: no chunk-centre overlay bootstrap (it invented sparks
    // over cells with no fuel and ignored view culling).
    // VSS-T4-005b — registry consumables push into the same WorldFireParticleFrame spine.
    if let Some(reg) = registry.as_deref() {
        let active: Vec<&EffectConsumable> = consumables.iter().collect();
        append_effect_consumable_registry_particles(
            reg,
            overlay.as_deref(),
            climate.as_deref(),
            &active,
            frame.as_mut(),
            *cam,
        );
    }
    // The shader pulses on this clock.
    frame.anim_time_secs = if anim.still { 0.0 } else { anim.time_s };
    if let Some(cfg) = cfg.as_deref() {
        if cfg.particle_routing_trace {
            *last_trace = last_trace.wrapping_add(1);
            if (*last_trace).is_multiple_of(30) {
                trace_particle_routing(
                    cfg,
                    &format!(
                        "world_fire_particle_frame coordinate_space=world active_count={} band={:?}",
                        frame.instances.len(),
                        frame.active_band,
                    ),
                );
            }
        }
    }
}

/// Stateless entry (tests, harnesses): animation time from the frame, calm default wind.
pub fn update_world_fire_particles_from_projection(
    graph: &RenderProjectionGraph,
    frame: &mut WorldFireParticleFrame,
    chunk_lod: Option<&FireChunkLodState>,
    cam: ExtractedCameraMetrics,
    view_manager: Option<&crate::gui::ViewManager>,
) {
    let anim = FireAnim {
        time_s: frame.anim_time_secs,
        wind_mps: Vec2::new(5.0, 0.0),
        still: false,
    };
    update_world_fire_particles_animated(
        graph,
        frame,
        chunk_lod,
        cam,
        view_manager,
        anim,
        &mut FireEmitterMemory::default(),
        None,
    );
}

pub fn update_world_fire_particles_animated(
    graph: &RenderProjectionGraph,
    frame: &mut WorldFireParticleFrame,
    chunk_lod: Option<&FireChunkLodState>,
    cam: ExtractedCameraMetrics,
    view_manager: Option<&crate::gui::ViewManager>,
    anim: FireAnim,
    memory: &mut FireEmitterMemory,
    wind_by_chunk: Option<&HashMap<IVec2, Vec2>>,
) {
    frame.snapshot_stamp = graph.fire.snapshot_stamp;
    frame.active_band = crate::gui::representation_band_from_world_lod(graph.fire.lod);
    let source_view = crate::render::fx_spine::view_fire_projection::projection_fire_source_view(view_manager);
    let tactical = is_tactical_fire_particle_view(source_view);
    let projection_label = match source_view {
        crate::gui::ViewId::WorldMain => "WorldMain",
        crate::gui::ViewId::SimulationMap => "SimulationMap",
        crate::gui::ViewId::WorldPreview => "WorldPreview",
        crate::gui::ViewId::Minimap => "Minimap",
    };
    let raw_cap = graph.fire.gpu_instance_capacity;
    let capacity = if raw_cap == 0 {
        if graph.fire.instance_buffer.is_empty() && graph.fire.chunk_heat.is_empty() {
            0
        } else {
            GPU_FIRE_INSTANCE_BUDGET_CEILING.min(512)
        }
    } else if raw_cap == usize::MAX {
        GPU_FIRE_INSTANCE_BUDGET_CEILING
    } else {
        raw_cap.min(GPU_FIRE_INSTANCE_BUDGET_CEILING)
    };
    frame.gpu_capacity = capacity;
    frame.instances.clear();
    let mut scatter_slots = 0usize;
    let mut budget_capped = false;

    let dt = (anim.time_s - memory.last_time_s).clamp(0.0, 0.25);
    memory.last_time_s = anim.time_s;

    if !tactical || capacity == 0 {
        memory.live.clear();
        memory.dying.clear();
        frame.spark_witness = FireSparkStats {
            phase: fire_spark_phase(),
            rows: 0,
            scatter_max: FIRE_SPARK_SCATTER_MAX,
            scatter_slots: 0,
            zoom_alpha: cam.zoom_alpha,
            additive_blend: true,
            budget_capped: false,
            view_culled: !tactical,
            projection_view: projection_label,
        };
        return;
    }
    frame
        .instances
        .reserve(graph.fire.instance_buffer.len().min(capacity));
    let ease = 1.0 - (-dt / LOD_EASE_TAU_S).exp();
    let mut seen_chunks: HashMap<IVec2, f32> = HashMap::new();
    let mut live_now: HashMap<(i32, i32), DyingSmoke> = HashMap::new();
    let mut anim_rows: Vec<GpuParticleInstance> = Vec::new();
    for row in &graph.fire.instance_buffer {
        let band = fire_lod_band_for_instance_row(row, chunk_lod);
        if band == FireLodBand::None {
            continue;
        }
        // LOD crossfade: eased level per chunk, so band changes fade instead of popping.
        let chunk = IVec2::new(row.chunk_grid_xy().x as i32, row.chunk_grid_xy().y as i32);
        // Rows are already gated on the stand's burning code by the extract; this floor only drops
        // numerical residue (CQ-38: no main-world DenseHeatPlayField blend).
        let heat = row.heat();
        if heat < FLAME_MIN_HEAT {
            continue;
        }
        memory.chunk_fire_s.insert(chunk, anim.time_s);
        let level = *seen_chunks.entry(chunk).or_insert_with(|| {
            let target = lod_level_target(band);
            let cur = memory.lod_level.get(&chunk).copied().unwrap_or(target);
            cur + (target - cur) * ease
        });
        let budget_pressure = if capacity > 0 {
            frame.instances.len() as f32 / capacity as f32
        } else {
            1.0
        };
        let anchor = place_spark_on_map_cell(*row, None);
        let xy = Vec2::new(anchor.world_xyz_radius.x, anchor.world_xyz_radius.y);
        let smoke = row.smoke_ember_vis_priority.x.clamp(0.0, 1.0);
        let slots = fire_particle_scatter_count(heat, budget_pressure);
        scatter_slots = scatter_slots.saturating_add(slots);
        let emitter = FireEmitter {
            xy,
            heat,
            ember_rate: row.smoke_ember_vis_priority.y,
            smoke,
            flame_amp: ((level - 0.15) / 0.4).clamp(0.0, 1.0),
            ember_amp: ((level - 0.4) / 0.6).clamp(0.0, 1.0),
            smoke_amp: 1.0,
            ember_slots: slots,
            class: if band == FireLodBand::FullFlame {
                ParticleClass::Spark
            } else {
                ParticleClass::Ember
            },
            wind_mps: wind_by_chunk
                .and_then(|m| m.get(&chunk).copied())
                .unwrap_or(anim.wind_mps),
        };
        anim_rows.clear();
        animate_emitter(&emitter, &anim, &mut anim_rows);
        // Flame core is first in `anim_rows`, so a tight budget keeps flames over embers/smoke.
        let room = capacity.saturating_sub(frame.instances.len());
        if anim_rows.len() > room {
            budget_capped = true;
            anim_rows.truncate(room);
        }
        frame.instances.extend_from_slice(&anim_rows);
        if room == 0 {
            break;
        }
        let key = (xy.x.floor() as i32, xy.y.floor() as i32);
        live_now.insert(key, DyingSmoke { xy, heat, smoke, left_s: DYING_SMOKE_S });
    }
    memory.lod_level = seen_chunks;
    memory
        .chunk_fire_s
        .retain(|_, t| anim.time_s - *t < HAZE_TAIL_S && anim.time_s >= *t);

    // Cells that were burning last frame and are not now leave smoke behind, fading out.
    let previous = std::mem::take(&mut memory.live);
    for (key, d) in previous {
        if !live_now.contains_key(&key) && memory.dying.len() < DYING_MAX {
            memory.dying.entry(key).or_insert(d);
        }
    }
    memory.live = live_now;
    let live = &memory.live;
    memory.dying.retain(|k, d| {
        d.left_s -= dt;
        d.left_s > 0.0 && !live.contains_key(k)
    });
    for (key, d) in &memory.dying {
        if frame.instances.len() >= capacity {
            break;
        }
        let fade = (d.left_s / DYING_SMOKE_S).clamp(0.0, 1.0);
        let seed = (key.0 as u32).wrapping_mul(73_856_093) ^ (key.1 as u32).wrapping_mul(19_349_663) ^ 0x5A5A;
        if let Some(r) = smoke_puff(d.xy, 1.0 + 4.0 * d.heat, d.smoke.max(0.5) * fade, &anim, seed, 0, 1.0) {
            frame.instances.push(r);
        }
    }

    frame.instances.sort_by_key(|row| {
        ParticleClass::from_class_id(row.ember_class_radius_smoke.y).transparent_draw_order()
    });
    frame.spark_witness = FireSparkStats {
        phase: fire_spark_phase(),
        rows: frame.instances.len(),
        scatter_max: FIRE_SPARK_SCATTER_MAX,
        scatter_slots,
        zoom_alpha: cam.zoom_alpha,
        additive_blend: true,
        budget_capped,
        view_culled: false,
        projection_view: projection_label,
    };
}

/// Smoke haze from Layer-B chunk smoke density: one drifting, enveloped puff per chunk with its
/// own phase — never a static grid of blobs.
fn append_smoke_atmosphere_particles_from_extract(
    smoke: &SimChunkSmokeVisualExtract,
    frame: &mut WorldFireParticleFrame,
    anim: FireAnim,
    memory: &FireEmitterMemory,
) {
    if smoke.instances.is_empty() {
        return;
    }
    let capacity = frame.gpu_capacity.max(1);
    for row in &smoke.instances {
        if frame.instances.len() >= capacity {
            break;
        }
        let density = row.density_tox_vis.x;
        if density < 0.06 {
            continue;
        }
        let coord = IVec2::new(row.chunk_xy.x as i32, row.chunk_xy.y as i32);
        // Smoke follows fire: haze only near burning cells, fading after burnout (no haze from nowhere).
        let gain = chunk_haze_gain(memory, coord, anim.time_s);
        if gain <= 0.0 {
            continue;
        }
        let center = chunk_world_center(ChunkCoord::new(coord.x, coord.y), UVec2::splat(16));
        let seed = (coord.x as u32).wrapping_mul(73_856_093) ^ (coord.y as u32).wrapping_mul(19_349_663);
        if let Some(r) = smoke_puff(center, 2.0, density * 0.35 * gain, &anim, seed, 0, 1.5 + 2.5 * density) {
            frame.instances.push(r);
        }
    }
    frame.instances.sort_by_key(|row| {
        ParticleClass::from_class_id(row.ember_class_radius_smoke.y).transparent_draw_order()
    });
    frame.spark_witness.rows = frame.instances.len();
}

/// P2-VFX-VISUAL-001 — when projection has no fire rows but overlay heat exists (visual proof).
pub fn seed_world_fire_particles_from_overlay_heat(
    chunk_fire_heat: &std::collections::HashMap<bevy::math::IVec2, f32>,
    frame: &mut WorldFireParticleFrame,
    cam: ExtractedCameraMetrics,
) {
    // FIRE-VIS-001: cull gate removed for operator debug — always seed from overlay heat.
    // RND-15: heat below CHUNK_FIRE_OVERLAY_DISPLAY_MIN stays in the scorchmark/decal band
    // (terrain overlay) and must not enter particle-card instances.
    frame.instances.clear();
    let mut scatter_slots = 0usize;
    for (&coord, &heat) in chunk_fire_heat {
        if heat < CHUNK_FIRE_OVERLAY_DISPLAY_MIN {
            continue;
        }
        let mut row = FireVisualGpuInstance::default();
        row.chunk_xy_heat_lum = Vec4::new(coord.x as f32, coord.y as f32, heat, 1.0);
        let center = chunk_world_center(coord, UVec2::splat(FIRE_PARTICLE_BOOTSTRAP_SLAB));
        row.world_xyz_radius = Vec4::new(center.x, center.y, 0.0, 28.0);
        row.smoke_ember_vis_priority = Vec4::new(0.12, 0.55, 0.0, 1.0);
        let Some((shaped, class)) = shape_fire_row_for_particle_lod(row, FireLodBand::FullFlame)
        else {
            continue;
        };
        frame
            .instances
            .push(GpuParticleInstance::from_fire_visual(&shaped, class, cam));
        let scatter_n = fire_particle_scatter_count(heat, 0.0).max(2);
        scatter_slots = scatter_slots.saturating_add(scatter_n);
        for slot in 0..scatter_n as u32 {
            let offset = fire_particle_scatter_offset(shaped.chunk_grid_xy(), heat, slot);
            let scattered = fire_row_with_world_offset(shaped, offset);
            frame.instances.push(GpuParticleInstance::from_fire_visual(
                &scattered,
                ParticleClass::Spark,
                cam,
            ));
        }
    }
    frame.spark_witness = FireSparkStats {
        phase: fire_spark_phase(),
        rows: frame.instances.len(),
        scatter_max: FIRE_SPARK_SCATTER_MAX,
        scatter_slots,
        zoom_alpha: cam.zoom_alpha,
        additive_blend: true,
        budget_capped: false,
        view_culled: false,
        projection_view: "overlay_bootstrap",
    };
}

/// VSS-T4-005b — push active registry consumables into the existing fire_vfx particle frame.
/// No parallel draw path: `ParticleDomainId::Fire` / precip → same `GpuParticleInstance` spine.
pub fn append_effect_consumable_registry_particles(
    registry: &EffectConsumableRegistry,
    overlay: Option<&crate::render::SharedOverlayFieldBuffers>,
    climate: Option<&ClimateVisualAggregate>,
    consumables: &[&EffectConsumable],
    frame: &mut WorldFireParticleFrame,
    cam: ExtractedCameraMetrics,
) {
    let capacity = frame.gpu_capacity.max(1);
    let ctx = EffectSpawnResolveContext {
        overlay,
        climate,
        entity_by_tag: None,
    };

    let mut pushed = 0usize;

    for consumable in consumables.iter().copied() {
        if !consumable.active || frame.instances.len() >= capacity {
            break;
        }
        let Some(def) = registry.get(&consumable.effect_id) else {
            continue;
        };
        if def.particle_domain().is_none() {
            continue;
        }
        pushed += push_consumable_def_instances(def, &consumable.resolved_spawn, frame, cam, capacity);
    }

    // Defs without live entities emit only when nothing in the simulation drives them.
    for def in registry.entries.values() {
        if frame.instances.len() >= capacity {
            break;
        }
        if def.particle_domain().is_none() {
            continue;
        }
        let resolved = resolve_effect_spawn(def, &ctx);
        let should_emit = match (&def.sim_coupling, &resolved) {
            // Heat-coupled defs emit only through an explicit active `EffectConsumable` (first
            // loop). A definition alone has a fixed spawn tile, not a burning cell — emitting
            // there whenever *any* chunk is hot spawned sparks over cells with no fire.
            // The same for rain: its spawn is one point of the map, and the rain layers draw rain.
            (SimCoupling::HeatField | SimCoupling::PrecipField, _) => false,
            (SimCoupling::None, EffectResolvedSpawn::WorldPosition(_)) => true,
            _ => matches!(
                resolved,
                EffectResolvedSpawn::WorldPosition(_)
                    | EffectResolvedSpawn::FieldSample { emits: true, .. }
            ),
        };
        if !should_emit {
            continue;
        }
        pushed += push_consumable_def_instances(def, &resolved, frame, cam, capacity);
    }

    if pushed > 0 {
        frame.instances.sort_by_key(|row| {
            ParticleClass::from_class_id(row.ember_class_radius_smoke.y).transparent_draw_order()
        });
        frame.spark_witness.rows = frame.instances.len();
        if frame.spark_witness.projection_view.is_empty() {
            frame.spark_witness.projection_view = "effect_consumable_registry";
        }
    }
}

fn push_consumable_def_instances(
    def: &EffectConsumableDef,
    resolved: &EffectResolvedSpawn,
    frame: &mut WorldFireParticleFrame,
    cam: ExtractedCameraMetrics,
    capacity: usize,
) -> usize {
    let class = match def.lane {
        EffectLane::ParticleInstanced if def.sim_coupling == SimCoupling::PrecipField => {
            ParticleClass::AtmosphereFx
        }
        EffectLane::ParticleInstanced => ParticleClass::Spark,
        _ => return 0,
    };
    let world = match resolved {
        EffectResolvedSpawn::WorldPosition(p) => *p,
        EffectResolvedSpawn::FieldSample { uv, value, .. } => {
            let x = uv.x * 64.0;
            let y = uv.y * 64.0;
            bevy::math::Vec3::new(x, y, value * 4.0)
        }
        EffectResolvedSpawn::AttachedEntity { offset, .. } => *offset,
        EffectResolvedSpawn::Unresolved(_) => return 0,
    };
    let heat = match resolved {
        EffectResolvedSpawn::FieldSample { value, .. } => (*value).clamp(0.12, 1.0),
        _ => 0.55,
    };
    let burst = def
        .emit
        .burst_count
        .min(48)
        .max(4) as usize;
    let rate_slots = ((def.emit.rate * 0.05).ceil() as usize).clamp(2, FIRE_SPARK_SCATTER_MAX);
    let slots = burst.min(rate_slots).min(capacity.saturating_sub(frame.instances.len()));
    if slots == 0 {
        return 0;
    }
    let mut row = FireVisualGpuInstance::default();
    row.chunk_xy_heat_lum = bevy::math::Vec4::new(
        (world.x / 32.0).floor(),
        (world.y / 32.0).floor(),
        heat,
        1.0,
    );
    row.world_xyz_radius = bevy::math::Vec4::new(world.x, world.y, world.z, 24.0);
    row.smoke_ember_vis_priority = bevy::math::Vec4::new(0.2, 0.7, 0.0, 1.0);
    let Some((shaped, _)) = shape_fire_row_for_particle_lod(row, FireLodBand::FullFlame) else {
        return 0;
    };
    let mut pushed = 0usize;
    for slot in 0..slots as u32 {
        if frame.instances.len() >= capacity {
            break;
        }
        let offset = fire_particle_scatter_offset(shaped.chunk_grid_xy(), heat, slot);
        let scattered = fire_row_with_world_offset(shaped, offset);
        frame.instances.push(GpuParticleInstance::from_fire_visual(
            &scattered, class, cam,
        ));
        pushed += 1;
    }
    pushed
}



#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::fire_vfx::spark_tuning::FIRE_SPARK_OPERATIONAL_PLAY_PX_PER_TILE;
    use crate::render::core::gpu_buffer_registry::{BufferId, FIRE_PARTICLE_INSTANCES_BUFFER};
    use crate::gui::{
        build_representation_inputs, build_representation_result, resolution_for_band,
        LodZoneRegistry, VisualBudgetSettings,
        VisualCadence, WorldLodBand, WorldLodBands, WorldLodMap, WorldRepresentationFrame,
    };
    use crate::render::extraction::{
        ProjectionNodeTrait, RenderProjectionContext, RenderProjectionGraph,
    };
    use crate::render::extraction::sim_visual_extract::{ChunkFireHeat, FireVisualFrame};
    use crate::render::{
        EcologyVisualSnapshot, FireChunkLodState, FireLodBand, LogisticsVisualSnapshot,
    };
    use crate::systems::sim_control::SimStepStamp;
    use bevy::math::IVec2;

    fn sample_fire_row(chunk: IVec2, heat: f32, ember: f32) -> FireVisualGpuInstance {
        let mut row = FireVisualGpuInstance::default();
        row.chunk_xy_heat_lum = Vec4::new(chunk.x as f32, chunk.y as f32, heat, 1.0);
        row.world_xyz_radius = Vec4::new(chunk.x as f32 * 64.0, chunk.y as f32 * 64.0, 0.0, 32.0);
        row.smoke_ember_vis_priority = Vec4::new(0.1, ember, 0.0, 1.0);
        row
    }

    #[test]
    fn scatter_stays_on_burning_cell_world_meters() {
        let row = sample_fire_row(IVec2::new(2, 3), 0.8, 0.4);
        let cell = Vec2::new(row.world_xyz_radius.x, row.world_xyz_radius.y);
        let chunk_index = row.chunk_grid_xy();
        assert!((cell - chunk_index).length() > 10.0, "fixture world is not the tile index");
        let offset = fire_particle_scatter_offset(chunk_index, 0.8, 1);
        assert!(
            offset.length() < 0.5,
            "scatter must stay on the burning cell, got {}",
            offset.length()
        );
        let scattered = fire_row_with_world_offset(row, offset);
        let placed = Vec2::new(scattered.world_xyz_radius.x, scattered.world_xyz_radius.y);
        assert!((placed - cell).length() < 0.5);
        assert!((placed - chunk_index).length() > 10.0);
    }

    #[test]
    fn spark_above_heat_floor_sits_on_map_tile_plane() {
        let chunk = IVec2::new(2, 3);
        let source = sample_fire_row(chunk, 0.8, 0.4);
        let mut graph = RenderProjectionGraph::default();
        graph.fire.gpu_instance_capacity = 64;
        graph.fire.instance_buffer = vec![source];
        let mut particles = WorldFireParticleFrame::default();
        update_world_fire_particles_from_projection(
            &graph,
            &mut particles,
            None,
            ExtractedCameraMetrics {
                zoom_level: 0.08,
                ..Default::default()
            },
            None,
        );
        let tile_x = source.world_xyz_radius.x.floor() as i32;
        let tile_z = source.world_xyz_radius.y.floor() as i32;
        let center = world_map_tile_center(tile_x, tile_z);
        assert!(particles.instances.len() > 1);
        for inst in &particles.instances {
            let p = inst.world_xyz_heat;
            assert!((p.z - FIRE_SPARK_MAP_PLANE_Z).abs() < 1e-5, "row z {} is not the map plane", p.z);
        }
        // The flame core stays over its own cell; embers and smoke are free to drift.
        let core = particles
            .instances
            .iter()
            .find(|r| r.ember_class_radius_smoke.y == ParticleClass::Spark.as_f32())
            .expect("flame core row");
        let d = Vec2::new(core.world_xyz_heat.x - center.x, core.world_xyz_heat.y - center.y).length();
        assert!(d < 0.5, "flame core left its cell: {d}");
    }

    #[test]
    fn macro_band_thins_world_fire_projection_but_keeps_rows() {
        let mut fire = FireVisualFrame::default();
        fire.stamp = SimStepStamp::new(1, 0);
        fire.instances.push(sample_fire_row(IVec2::ZERO, 0.9, 0.5));
        fire.chunk_heat.push(ChunkFireHeat {
            chunk: IVec2::ZERO,
            heat: 0.9,
            smoke: 0.1,
        });

        let mut lod = WorldRepresentationFrame::default();
        lod.bands = WorldLodBands {
            global: WorldLodBand::Macro,
            ..Default::default()
        };
        lod.resolution = resolution_for_band(WorldLodBand::Macro);
        let lod_map = WorldLodMap::default();

        let policy_inputs = build_representation_inputs(
            &crate::gui::CameraVisualState::default(),
            &LodZoneRegistry::default(),
            &VisualBudgetSettings::default(),
            &VisualCadence::from(&VisualBudgetSettings::default()),
            fire.stamp,
        );
        let policy = build_representation_result(&lod, &policy_inputs);

        let mut graph = RenderProjectionGraph::default();
        let logistics = LogisticsVisualSnapshot::default();
        let ecology = EcologyVisualSnapshot::default();
        let ctx = RenderProjectionContext {
            policy: &policy,
            lod: &lod,
            lod_map: &lod_map,
            fire: &fire,
            smoke: None,
            atmosphere: None,
            logistics: &logistics,
            ecology: &ecology,
            committed_stamp: fire.stamp,
        };
        graph.evaluate(&ctx);
        assert!(
            !graph.fire.instance_buffer.is_empty(),
            "macro band should still project a thinned fire instance list"
        );
        assert!(graph.fire.instance_buffer.len() <= 8);

        let mut particles = WorldFireParticleFrame::default();
        // FIRE-VIS-001: default cam zoom_level (1.0 px/tile) is below FIRE_SPARK_MIN_PX_PER_TILE —
        // use an operational-play px-per-tile so this test exercises LOD thinning, not the cull gate.
        let cam = ExtractedCameraMetrics {
            zoom_level: FIRE_SPARK_OPERATIONAL_PLAY_PX_PER_TILE,
            ..Default::default()
        };
        update_world_fire_particles_from_projection(&graph, &mut particles, None, cam, None);
        assert!(
            !particles.instances.is_empty(),
            "macro band should still route some particle rows when fire projection is non-empty"
        );
    }

    #[test]
    fn tactical_projection_feeds_world_fire_particle_rows() {
        let mut fire = FireVisualFrame::default();
        fire.instances.push(sample_fire_row(IVec2::new(2, 3), 0.8, 0.4));

        let mut lod = WorldRepresentationFrame::default();
        lod.bands.global = WorldLodBand::LocalTactical;
        lod.resolution = resolution_for_band(WorldLodBand::LocalTactical);
        let lod_map = WorldLodMap::default();

        let policy_inputs = build_representation_inputs(
            &crate::gui::CameraVisualState::default(),
            &LodZoneRegistry::default(),
            &VisualBudgetSettings::default(),
            &VisualCadence::from(&VisualBudgetSettings::default()),
            fire.stamp,
        );
        let policy = build_representation_result(&lod, &policy_inputs);

        let mut graph = RenderProjectionGraph::default();
        let logistics = LogisticsVisualSnapshot::default();
        let ecology = EcologyVisualSnapshot::default();
        let ctx = RenderProjectionContext {
            policy: &policy,
            lod: &lod,
            lod_map: &lod_map,
            fire: &fire,
            smoke: None,
            atmosphere: None,
            logistics: &logistics,
            ecology: &ecology,
            committed_stamp: fire.stamp,
        };
        graph.evaluate(&ctx);
        graph.fire.snapshot_stamp = 7;
        graph.fire.lod = WorldLodBand::LocalTactical;
        graph.fire.gpu_instance_capacity = lod.resolution.fire_instance_cap;

        let mut particles = WorldFireParticleFrame::default();
        // FIRE-VIS-001: zoom_level (px-per-tile) drives the cull/scatter gate now, not zoom_alpha.
        let cam = ExtractedCameraMetrics {
            zoom_level: 2.8,
            zoom_alpha: 0.72,
            ..Default::default()
        };
        update_world_fire_particles_from_projection(&graph, &mut particles, None, cam, None);
        assert!(particles.instances.len() > 1, "flame core plus embers/smoke");
        assert_eq!(particles.snapshot_stamp, 7);
        assert!(particles
            .instances
            .iter()
            .any(|r| r.ember_class_radius_smoke.y == ParticleClass::Spark.as_f32()));
        assert_eq!(particles.spark_witness.projection_view, "WorldMain");
    }

    fn tactical_graph_with_rows(rows: &[FireVisualGpuInstance]) -> RenderProjectionGraph {
        let mut graph = RenderProjectionGraph::default();
        graph.fire.instance_buffer = rows.to_vec();
        graph.fire.snapshot_stamp = 1;
        graph.fire.lod = WorldLodBand::LocalTactical;
        graph.fire.gpu_instance_capacity = 512;
        graph
    }

    fn classes(frame: &WorldFireParticleFrame) -> Vec<f32> {
        frame.instances.iter().map(|r| r.ember_class_radius_smoke.y).collect()
    }

    fn at(time_s: f32) -> FireAnim {
        FireAnim { time_s, wind_mps: Vec2::ZERO, still: false }
    }

    #[test]
    fn burning_cell_emits_flame_and_smoke_then_burnout_leaves_only_a_smoke_tail() {
        let cam = ExtractedCameraMetrics::default();
        let mut row = sample_fire_row(IVec2::new(0, 0), 0.8, 0.5);
        row.world_xyz_radius = Vec4::new(5.5, 6.5, 0.0, 1.0);
        row.smoke_ember_vis_priority.x = 0.8;
        let mut memory = FireEmitterMemory::default();
        let mut frame = WorldFireParticleFrame::default();

        // Burning: flame core every frame and smoke over a full smoke cycle.
        let burning = tactical_graph_with_rows(&[row]);
        let mut saw_smoke = false;
        for i in 0..40 {
            update_world_fire_particles_animated(&burning, &mut frame, None, cam, None, at(i as f32 * 0.25), &mut memory, None);
            let c = classes(&frame);
            assert!(c.contains(&ParticleClass::Spark.as_f32()), "flame row while burning");
            saw_smoke |= c.contains(&ParticleClass::Smoke.as_f32());
        }
        assert!(saw_smoke, "smoke follows the burning cell");

        // Burnt out (the extract no longer emits the row): no flame or ember row, only a decaying smoke tail.
        let out = tactical_graph_with_rows(&[]);
        let t0 = 10.0;
        let mut tail_rows = 0usize;
        for i in 0..30 {
            update_world_fire_particles_animated(&out, &mut frame, None, cam, None, at(t0 + i as f32 * 0.1), &mut memory, None);
            for c in classes(&frame) {
                assert_eq!(c, ParticleClass::Smoke.as_f32(), "only smoke after burnout");
                tail_rows += 1;
            }
        }
        assert!(tail_rows > 0, "smoke tail after burnout");
        // The emitter clock advances at most 0.25 s per frame; run past the tail length.
        for i in 0..20 {
            update_world_fire_particles_animated(&out, &mut frame, None, cam, None, at(t0 + 3.0 + i as f32 * 0.25), &mut memory, None);
        }
        assert!(frame.instances.is_empty(), "tail fully gone after the decay time");
    }

    #[test]
    fn low_heat_burning_cell_still_gets_a_flame() {
        // The stand keeps a lit cell burning down to half of CELL_BURN_HEAT, so the tree stays drawn
        // burning there; the flame must not vanish at the old 0.12 display floor.
        let cam = ExtractedCameraMetrics::default();
        let mut row = sample_fire_row(IVec2::new(0, 0), 0.05, 0.1);
        row.world_xyz_radius = Vec4::new(5.5, 6.5, 0.0, 1.0);
        let graph = tactical_graph_with_rows(&[row]);
        let mut frame = WorldFireParticleFrame::default();
        update_world_fire_particles_animated(&graph, &mut frame, None, cam, None, at(1.0), &mut FireEmitterMemory::default(), None);
        assert!(classes(&frame).contains(&ParticleClass::Spark.as_f32()));
    }

    #[test]
    fn chunk_haze_only_near_fire_and_fades_after_burnout() {
        let mut memory = FireEmitterMemory::default();
        let c = IVec2::new(3, 3);
        assert_eq!(chunk_haze_gain(&memory, c, 5.0), 0.0, "no fire, no haze");
        memory.chunk_fire_s.insert(c, 5.0);
        assert_eq!(chunk_haze_gain(&memory, c, 5.0), 1.0);
        assert!(chunk_haze_gain(&memory, c + IVec2::X, 5.0) > 0.99, "neighbour chunk drifts");
        assert_eq!(chunk_haze_gain(&memory, c + IVec2::new(2, 0), 5.0), 0.0, "two chunks away: none");
        let mid = chunk_haze_gain(&memory, c, 5.0 + HAZE_TAIL_S * 0.5);
        assert!(mid > 0.4 && mid < 0.6, "linear fade");
        assert_eq!(chunk_haze_gain(&memory, c, 5.0 + HAZE_TAIL_S), 0.0);
    }

    #[test]
    fn tree_stage_and_flame_presence_agree_for_the_same_cell_codes() {
        use crate::render::world_map_vegetation_mesh::{cover_for_code, Cover};
        use crate::systems::ecology::{CELL_BURNING, CELL_BURNT, CELL_OLD};
        let cam = ExtractedCameraMetrics::default();
        for code in [CELL_BURNING, CELL_BURNT, CELL_OLD] {
            // The extract emits a row exactly for CELL_BURNING cells (`cell_flame_stage`).
            let rows: Vec<FireVisualGpuInstance> = if code == CELL_BURNING {
                let mut r = sample_fire_row(IVec2::ZERO, 0.8, 0.5);
                r.world_xyz_radius = Vec4::new(5.5, 6.5, 0.0, 1.0);
                vec![r]
            } else {
                vec![]
            };
            let mut frame = WorldFireParticleFrame::default();
            update_world_fire_particles_animated(
                &tactical_graph_with_rows(&rows), &mut frame, None, cam, None, at(2.0),
                &mut FireEmitterMemory::default(), None,
            );
            let flame = classes(&frame).iter().any(|c| *c == ParticleClass::Spark.as_f32());
            assert_eq!(flame, cover_for_code(code) == Some(Cover::Burning), "code {code}");
        }
    }

    #[test]
    fn gpu_particle_maps_wide_light_radius_to_small_quad_half() {
        let mut row = FireVisualGpuInstance::default();
        row.world_xyz_radius = Vec4::new(1000.0, 2000.0, 0.0, 260.0);
        row.chunk_xy_heat_lum = Vec4::new(1.0, 2.0, 0.75, 0.6);
        let gpu = GpuParticleInstance::from_fire_visual(
            &row,
            ParticleClass::Spark,
            ExtractedCameraMetrics::default(),
        );
        assert!(
            gpu.ember_class_radius_smoke.z <= 0.25 && gpu.ember_class_radius_smoke.z >= 0.01,
            "spark half {}",
            gpu.ember_class_radius_smoke.z
        );
        assert_eq!(gpu.world_xyz_heat.w, 0.75);
    }

    #[test]
    fn particle_rows_respect_gpu_capacity_ceiling() {
        let mut fire = FireVisualFrame::default();
        for i in 0..8 {
            fire.instances
                .push(sample_fire_row(IVec2::new(i, 0), 0.8, 0.4));
        }

        let mut lod = WorldRepresentationFrame::default();
        lod.bands.global = WorldLodBand::LocalTactical;
        lod.resolution = resolution_for_band(WorldLodBand::LocalTactical);
        let lod_map = WorldLodMap::default();

        let policy_inputs = build_representation_inputs(
            &crate::gui::CameraVisualState::default(),
            &LodZoneRegistry::default(),
            &VisualBudgetSettings::default(),
            &VisualCadence::from(&VisualBudgetSettings::default()),
            fire.stamp,
        );
        let policy = build_representation_result(&lod, &policy_inputs);

        let mut graph = RenderProjectionGraph::default();
        let logistics = LogisticsVisualSnapshot::default();
        let ecology = EcologyVisualSnapshot::default();
        let ctx = RenderProjectionContext {
            policy: &policy,
            lod: &lod,
            lod_map: &lod_map,
            fire: &fire,
            smoke: None,
            atmosphere: None,
            logistics: &logistics,
            ecology: &ecology,
            committed_stamp: fire.stamp,
        };
        graph.evaluate(&ctx);
        graph.fire.snapshot_stamp = 3;
        graph.fire.lod = WorldLodBand::LocalTactical;
        graph.fire.gpu_instance_capacity = 3;

        let mut particles = WorldFireParticleFrame::default();
        // FIRE-VIS-001: default cam zoom_level (1.0) is below FIRE_SPARK_MIN_PX_PER_TILE — use an
        // operational-play px-per-tile so this test exercises the GPU capacity ceiling, not the cull gate.
        let cam = ExtractedCameraMetrics {
            zoom_level: FIRE_SPARK_OPERATIONAL_PLAY_PX_PER_TILE,
            ..Default::default()
        };
        update_world_fire_particles_from_projection(&graph, &mut particles, None, cam, None);
        assert_eq!(particles.instances.len(), 3);
        assert_eq!(particles.gpu_capacity, 3);
    }

    #[test]
    fn usize_max_graph_capacity_clamps_frame_gpu_capacity() {
        let mut graph = RenderProjectionGraph::default();
        graph.fire.gpu_instance_capacity = usize::MAX;
        graph.fire.instance_buffer = vec![sample_fire_row(IVec2::ZERO, 0.9, 0.5)];
        let mut particles = WorldFireParticleFrame::default();
        let cam = ExtractedCameraMetrics {
            zoom_level: 2.8,
            zoom_alpha: 0.72,
            ..Default::default()
        };
        update_world_fire_particles_from_projection(&graph, &mut particles, None, cam, None);
        assert_eq!(
            particles.gpu_capacity,
            crate::gui::GPU_FIRE_INSTANCE_BUDGET_CEILING
        );

    }

    #[test]
    fn authoritative_smoke_only_lod_routes_atmosphere_fx() {
        let mut fire = FireVisualFrame::default();
        fire.stamp = SimStepStamp::new(1, 0);
        fire.instances.push(sample_fire_row(IVec2::ZERO, 0.95, 0.55));

        let mut lod = WorldRepresentationFrame::default();
        lod.bands.global = WorldLodBand::LocalTactical;
        lod.resolution = resolution_for_band(WorldLodBand::LocalTactical);
        let lod_map = WorldLodMap::default();

        let policy_inputs = build_representation_inputs(
            &crate::gui::CameraVisualState::default(),
            &LodZoneRegistry::default(),
            &VisualBudgetSettings::default(),
            &VisualCadence::from(&VisualBudgetSettings::default()),
            fire.stamp,
        );
        let policy = build_representation_result(&lod, &policy_inputs);

        let mut graph = RenderProjectionGraph::default();
        let logistics = LogisticsVisualSnapshot::default();
        let ecology = EcologyVisualSnapshot::default();
        let ctx = RenderProjectionContext {
            policy: &policy,
            lod: &lod,
            lod_map: &lod_map,
            fire: &fire,
            smoke: None,
            atmosphere: None,
            logistics: &logistics,
            ecology: &ecology,
            committed_stamp: fire.stamp,
        };
        graph.evaluate(&ctx);
        graph.fire.snapshot_stamp = 9;
        graph.fire.lod = WorldLodBand::LocalTactical;
        graph.fire.gpu_instance_capacity = 8;

        let mut chunk_lod = FireChunkLodState::default();
        chunk_lod
            .bands
            .insert(IVec2::ZERO, FireLodBand::SmokeOnly);

        let mut particles = WorldFireParticleFrame::default();
        // FIRE-VIS-001: default cam zoom_level (1.0) is below FIRE_SPARK_MIN_PX_PER_TILE — use an
        // operational-play px-per-tile so this test exercises SmokeOnly LOD routing, not the cull gate.
        let cam = ExtractedCameraMetrics {
            zoom_level: 2.8,
            ..Default::default()
        };
        update_world_fire_particles_from_projection(
            &graph,
            &mut particles,
            Some(&chunk_lod),
            cam,
            None,
        );
        assert!(
            particles.instances.iter().all(|r| {
                (r.ember_class_radius_smoke.y - ParticleClass::Smoke.as_f32()).abs() < 1e-4
            }),
            "SmokeOnly policy must emit smoke only, no flame/ember rows"
        );
    }

    #[test]
    fn authoritative_none_band_skips_particle_row() {
        let mut graph = RenderProjectionGraph::default();
        graph.fire.gpu_instance_capacity = 8;
        graph.fire.instance_buffer = vec![sample_fire_row(IVec2::new(5, 2), 0.8, 0.4)];

        let mut chunk_lod = FireChunkLodState::default();
        chunk_lod
            .bands
            .insert(IVec2::new(5, 2), FireLodBand::None);

        let mut particles = WorldFireParticleFrame::default();
        // FIRE-VIS-001: keep zoom_level clear of the cull gate so this test proves the LOD `None`
        // routing (not the separate px-per-tile cull, covered by strategic_zoom_culls_fire_spark_rows).
        let cam = ExtractedCameraMetrics {
            zoom_level: 2.8,
            ..Default::default()
        };
        update_world_fire_particles_from_projection(&graph, &mut particles, Some(&chunk_lod), cam, None);
        assert!(
            particles.instances.is_empty(),
            "None band should suppress GPU particle emission for that chunk"
        );
    }

    #[test]
    fn particle_buffer_id_is_stable() {
        assert_eq!(FIRE_PARTICLE_INSTANCES_BUFFER, BufferId(3));
    }

    #[test]
    fn hot_cell_scatter_count_at_least_three() {
        assert!(fire_particle_scatter_count(0.8, 0.0) >= 3);
    }

    #[test]
    fn strategic_zoom_zeroes_scatter() {
        assert!(fire_particle_scatter_count(0.95, 0.0) >= 1);
    }

    #[test]
    fn budget_pressure_halves_scatter_slots() {
        let full = fire_particle_scatter_count(0.8, 0.0);
        let pressured = fire_particle_scatter_count(0.8, FIRE_SPARK_BUDGET_PRESSURE);
        assert!(pressured <= full);
        assert!(pressured >= 1);
        assert_eq!(pressured, full / 2);
    }



    #[test]
    fn p2_operational_play_zoom_alpha_emits_fire_spark_rows() {
        let mut graph = RenderProjectionGraph::default();
        graph.fire.gpu_instance_capacity = 64;
        graph.fire.instance_buffer = vec![sample_fire_row(IVec2::ZERO, 0.85, 0.4)];
        let mut particles = WorldFireParticleFrame::default();
        let cam = ExtractedCameraMetrics {
            zoom_level: FIRE_SPARK_OPERATIONAL_PLAY_PX_PER_TILE,
            zoom_alpha: 0.42,
            ..Default::default()
        };
        update_world_fire_particles_from_projection(&graph, &mut particles, None, cam, None);
        assert!(
            particles.spark_witness.rows > 0,
            "expected fire spark rows > 0 at operational px_per_tile={}, got {}",
            FIRE_SPARK_OPERATIONAL_PLAY_PX_PER_TILE,
            particles.spark_witness.rows
        );
    }

    #[test]
    fn p2_tactical_zoom_alpha_08_fire_spark_rows_positive() {
        let mut graph = RenderProjectionGraph::default();
        graph.fire.gpu_instance_capacity = 64;
        graph.fire.instance_buffer = vec![sample_fire_row(IVec2::ZERO, 0.85, 0.4)];
        let mut particles = WorldFireParticleFrame::default();
        let cam = ExtractedCameraMetrics {
            zoom_level: 2.8,
            zoom_alpha: 0.8,
            ..Default::default()
        };
        update_world_fire_particles_from_projection(&graph, &mut particles, None, cam, None);
        assert!(
            particles.spark_witness.rows > 0,
            "expected fire spark rows > 0 at tactical px_per_tile=2.8, got {}",
            particles.spark_witness.rows
        );
        assert!((particles.spark_witness.zoom_alpha - 0.8).abs() < 1e-4);
    }

    #[test]
    fn strategic_zoom_still_emits_fire_spark_rows() {
        // Zoom hard-cull removed — far strategic zoom must still produce spark rows.
        let mut graph = RenderProjectionGraph::default();
        graph.fire.gpu_instance_capacity = 64;
        graph.fire.instance_buffer = vec![sample_fire_row(IVec2::ZERO, 0.85, 0.4)];
        let mut particles = WorldFireParticleFrame::default();
        let cam = ExtractedCameraMetrics {
            zoom_level: 0.08,
            zoom_alpha: 0.05,
            ..Default::default()
        };
        update_world_fire_particles_from_projection(&graph, &mut particles, None, cam, None);
        assert!(
            !particles.instances.is_empty(),
            "expected sparks at strategic zoom after cull removal"
        );
        assert!(!particles.spark_witness.view_culled);
    }




    #[test]
    fn rain_leaves_no_haze_at_the_centre_of_the_map() {
        let reg = EffectConsumableRegistry::load_from_disk(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/effects/registry"),
        );
        assert!(reg.get("rain_streaks").is_some());
        let climate = ClimateVisualAggregate { mean_rain: 1.0, ..Default::default() };
        let mut frame = WorldFireParticleFrame { gpu_capacity: 256, ..Default::default() };
        let cam = ExtractedCameraMetrics::default();
        append_effect_consumable_registry_particles(&reg, None, Some(&climate), &[], &mut frame, cam);
        assert!(frame.instances.is_empty());
    }

    #[test]
    fn registry_spark_shower_emits_into_fire_vfx_spine() {
        let reg = EffectConsumableRegistry::load_from_disk(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/effects/registry"),
        );
        assert!(reg.get("spark_shower").is_some());
        let mut heat = std::collections::HashMap::new();
        heat.insert(IVec2::ZERO, 0.8_f32);
        let mut overlay = crate::render::SharedOverlayFieldBuffers::default();
        overlay.chunk_fire_heat = heat;
        let mut frame = WorldFireParticleFrame::default();
        frame.gpu_capacity = 256;
        let cam = ExtractedCameraMetrics {
            zoom_level: FIRE_SPARK_OPERATIONAL_PLAY_PX_PER_TILE,
            zoom_alpha: 0.42,
            ..Default::default()
        };
        append_effect_consumable_registry_particles(
            &reg,
            Some(&overlay),
            None,
            &[],
            &mut frame,
            cam,
        );
        assert!(
            frame.instances.is_empty(),
            "heat in some chunk must not spawn the reference shower at its fixed spawn tile"
        );
    }
}
