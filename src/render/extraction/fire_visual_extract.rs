//! **Fire sim → chunk runtime → view visibility → LOD → per-view frames** (CPU). ECS reads happen only in
//! [`extract_fire_simulation_snapshot`]; [`crate::render::extraction::fire_view_extract::build_fire_visual_frames_by_view`] fills
//! [`crate::render::extraction::fire_view_extract::FireVisualFramesByView`] using per-view [`VisibleFireChunkSet`] and
//! [`WorldLodBand`](crate::gui::WorldLodBand)-clamped fire LOD. GPU / projection use [`crate::render::extraction::fire_view_extract::tactical_fire_visual`]
//! ([`ViewId::WorldMain`]); other [`ViewId`]s read their entry directly.
//! [`crate::render::extraction::RenderProjectionGraph`] (fire node evaluation) → render upload (`base_fire2_smoke.md`).
//! [`crate::compute::ComputeDispatchGraph`] runs on the same snapshots **before** render projection (compute LOD policy).
//!
//! ## Contract
//! 1. **`FireSimulationSnapshot`** — full per-chunk **sim** snapshot from one ECS pass (same rows as legacy `FireVisualFrame` source).
//!    [`extract_fire_simulation_snapshot`] is the **only** place that reads [`ChunkSurfaceFire`] for this path.
//! 2. **`FireVisualFramesByView`** — **render-facing** per view; must not read ECS fire components.
//! 3. **[`RenderProjectionGraph`]** — CPU projection orchestrator; fire node output is **extracted** for GPU instance upload.
//! 4. **`SharedOverlayFieldBuffers`** — derived from **full** [`FireSimulationSnapshot::chunk_heat`] (global overlay truth).

use crate::systems::fire::ember_physics::BurnStage;
use bevy::ecs::system::SystemParam;
use bevy::math::IVec2;
use bevy::prelude::*;

use std::collections::HashMap;

use crate::gui::{MapCameraSystemSet, ViewAuthoritySystemSet};
use crate::render::{
    attrib_fire_build_view_after, attrib_fire_build_view_before, attrib_fire_particles_after,
    attrib_fire_particles_before, attrib_fire_pipeline_after, attrib_fire_pipeline_before,
    attrib_fire_project_after, attrib_fire_project_before,
    build_fire_visual_frames_by_view, sync_active_fire_chunk_set, sync_fire_chunk_lod_from_snapshot,
    sync_visible_fire_chunks_from_views, tactical_fire_visual, ActiveFireChunkSet, ChunkCoord, FireChunk,
    FireChunkLodState, FireChunkRuntime, FireSimulationSnapshot, FireVisualFramesByView,
    VisibleFireChunkSet, FIRE_SIM_CHUNK_ACTIVE_EPS,
};
use crate::render::pipelines::overlay_field_buffers::{
    chunk_fire_heat_maps_differ, CHUNK_FIRE_OVERLAY_DISPLAY_MIN,
};
use crate::render::extraction::sim_visual_extract::{
    ChunkFireHeat, FireVisualGpuInstance, SimFireEmitterVisualExtract,
    FIRE_VISUAL_ACTIVE_HEAT_EPS,
};
use crate::gui::ReducedMotionSettings;
use crate::render::pixel_world::motion_still;
use crate::render::SharedOverlayFieldBuffers;
use crate::render::pipelines::light::{LightCategory, RequestLocalLight};
use crate::render::lighting::{
    build_fire_light_clusters_screen_capped, FIRE_LIGHT_PER_SCREEN_TILE_CAP, FIRE_LIGHT_SCREEN_TILE_SIZE,
    FireLightCluster, FireLightEmission as VisFireLightSample, FireLightType,
};
use crate::systems::atmosphere::AtmosphereDiagnostics;
use crate::systems::ecology::{ChunkCellStand, ChunkEcology, CELL_BURNING};
use crate::systems::fire::{
    ChunkFireOverlay, ChunkFuelProfile, ChunkSmokeField, ChunkSurfaceFire, FireLightEmission as SimFireLightEmission,
};
use crate::systems::weather::ChunkWeather;
use crate::terrain::generation::{Chunk, ChunkCellMatrix};
use crate::terrain::material::MaterializedChunk;

use super::fire_emission_profile::infer_fire_emission_profile;
use super::fire_extract_scan::{build_fire_extract_scan_set, fire_extract_glow_domain};
use super::render_projection_graph::{run_render_projection_graph, RenderProjectionGraph};
use super::smoke_visual_extract::{build_smoke_visual_extract, SmokeVisualBridgeStats};
use crate::render::extraction::visual_snapshot_commit::{commit_fire_visual_snapshot, CommittedVisualSnapshotFence};
use crate::render::extraction::extracted_camera_metrics::ExtractedCameraMetricsSet;
use crate::render::fire_vfx::{
    emit_world_fire_particles_from_projection, WorldFireParticleFrame,
};

/// Chunk-scale **regional** hints for fog / atmosphere (from `FireVisualFrame::instances`; no ECS scan).
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct FireAtmosphereAggregate {
    pub smoke_density: f32,
    pub smoke_color: Vec3,
    pub heat_energy: f32,
    pub ember_density: f32,
    pub visibility_loss: f32,
}

/// Frame-local cluster rows between cluster build and light emit (not entities).
#[derive(Resource, Default, Debug)]
struct FireClusterScratch {
    clusters: Vec<FireLightCluster>,
    /// Staging for [`FireExtractDiagnostics::last`] — merged in emit.
    cpu_light_instances_sampled: u32,
    cpu_light_clusters: u32,
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum FireVisualFrameSet {
    /// Sim ECS scan → [`FireSimulationSnapshot`] + [`FireChunkRuntime`]; stub view visibility + LOD; then [`FireVisualFrame`].
    BuildProfiles,
    /// Greedy merge → [`FireClusterScratch`].
    BuildClusters,
    /// Regional averages → [`FireAtmosphereAggregate`].
    BuildAtmosphere,
    /// `RequestLocalLight` messages for pooled lights.
    EmitLights,
    /// Future: GPU smoke / volume extract (buffer only).
    EmitSmoke,
    /// Post-LOD [`WorldFireParticleFrame`] from [`RenderProjectionGraph`].
    EmitParticles,
    /// Logistics / ecology overlay rows from projection + committed snapshots.
    EmitDomainOverlays,
    /// [`RenderProjectionGraph`] — fire node only in v1.
    ProjectGpu,
}

pub struct FireVisualFramePlugin;

impl Plugin for FireVisualFramePlugin {
    fn build(&self, app: &mut App) {
        // `detect_collapse_dust` (below) reads site collapses; declare the message it reads so the
        // plugin stands on its own (registering an existing message is a no-op).
        app.add_message::<crate::construction::SiteDestroyed>();
        app.add_plugins(crate::render::fx_spine::fire_streaming::FireStreamingPlugin);
        app.add_plugins(crate::render::particle_domains::ParticleDomainRegistryPlugin);
        app.add_plugins(crate::render::fire_vfx::EffectConsumableRegistryPlugin);
        app.add_message::<RequestLocalLight>()
            .configure_sets(Update, ViewAuthoritySystemSet::SyncViewManager)
            .init_resource::<FireSimulationSnapshot>()
            .init_resource::<FireChunkRuntime>()
            .init_resource::<VisibleFireChunkSet>()
            .init_resource::<FireChunkLodState>()
            .init_resource::<FireVisualFramesByView>()
            .init_resource::<RenderProjectionGraph>()
            .init_resource::<CommittedVisualSnapshotFence>()
            .init_resource::<crate::render::LogisticsVisualSnapshot>()
            .init_resource::<crate::render::EcologyVisualSnapshot>()
            .init_resource::<SimFireEmitterVisualExtract>()
            .init_resource::<crate::render::SimChunkSmokeVisualExtract>()
            .init_resource::<FireAtmosphereAggregate>()
            .init_resource::<FireClusterScratch>()
            .init_resource::<WorldFireParticleFrame>()
            .init_resource::<crate::render::fire_vfx::blast_dust::BlastDustBook>()
            .init_resource::<crate::render::DomainOverlayGpuFrame>()
            .init_resource::<ActiveFireChunkSet>()
            .init_resource::<crate::render::FirePlaybackStabilityStats>()
            .init_resource::<crate::render::view_runtime::PerViewRepresentationPolicy>()
            .init_resource::<SmokeVisualBridgeStats>()
            .init_resource::<crate::render::FireExtractCadence>()
            .init_resource::<crate::render::FireExtractClock>()
            .init_resource::<crate::render::FireExtractDiagnostics>()
            .init_resource::<crate::render::FireExtractDirtyQueue>()
            .init_resource::<crate::render::ChunkFireEntityIndex>()
            .init_resource::<crate::render::extraction::ProjectionGraphFrameCoherence>()
            .init_resource::<crate::render::FrameStallWatch>()
            .add_systems(
                Update,
                (
                    crate::render::bootstrap_chunk_fire_entity_index_if_empty,
                    crate::render::sync_chunk_fire_entity_index_added,
                    crate::render::sync_chunk_fire_entity_index_removed,
                )
                    .before(extract_fire_simulation_snapshot),
            )
            .configure_sets(Update, crate::render::fx_spine::fire_streaming::FireStreamingSleepWakeSet)
            .configure_sets(
                Update,
                (
                    FireVisualFrameSet::BuildProfiles
                        .after(ViewAuthoritySystemSet::SyncViewManager)
                        .after(MapCameraSystemSet::Smooth),
                    FireVisualFrameSet::BuildClusters.after(FireVisualFrameSet::BuildProfiles),
                    FireVisualFrameSet::BuildAtmosphere.after(FireVisualFrameSet::BuildClusters),
                    FireVisualFrameSet::EmitLights.after(FireVisualFrameSet::BuildAtmosphere),
                    FireVisualFrameSet::EmitSmoke.after(FireVisualFrameSet::EmitLights),
                    FireVisualFrameSet::ProjectGpu.after(FireVisualFrameSet::EmitSmoke),
                    FireVisualFrameSet::EmitParticles.after(FireVisualFrameSet::ProjectGpu),
                    FireVisualFrameSet::EmitDomainOverlays.after(FireVisualFrameSet::ProjectGpu),
                ),
            )
            .add_systems(
                Update,
                (
                    crate::render::fx_spine::fire_streaming::apply_fire_streaming_sleep_wake_system
                        .after(extract_fire_simulation_snapshot)
                        .in_set(crate::render::fx_spine::fire_streaming::FireStreamingSleepWakeSet),
                    sync_active_fire_chunk_set
                        .after(crate::render::fx_spine::fire_streaming::FireStreamingSleepWakeSet)
                        .before(build_fire_visual_frames_by_view),
                    crate::render::stall_substage_fire_sync_active,
                ),
            )
            .add_systems(
                Update,
                (
                    attrib_fire_pipeline_before,
                    crate::render::stall_substage_fire_pre_extract,
                    extract_fire_simulation_snapshot,
                    crate::render::stall_substage_fire_sim_snapshot,
                    sync_shared_overlay_from_simulation.after(extract_fire_simulation_snapshot),
                    crate::render::stall_substage_fire_sync_overlay,
                    sync_visible_fire_chunks_from_views.after(extract_fire_simulation_snapshot),
                    crate::render::stall_substage_fire_sync_visible,
                    sync_fire_chunk_lod_from_snapshot.after(extract_fire_simulation_snapshot),
                    crate::render::stall_substage_fire_sync_lod,
                    // PERF-INSTR-VFX-001: bracket the per-view extract/LOD rebuild → `fire_build_view`.
                    attrib_fire_build_view_before
                        .after(sync_active_fire_chunk_set)
                        .after(sync_visible_fire_chunks_from_views)
                        .after(sync_fire_chunk_lod_from_snapshot),
                    build_fire_visual_frames_by_view
                        .after(attrib_fire_build_view_before)
                        .after(sync_active_fire_chunk_set)
                        .after(sync_visible_fire_chunks_from_views)
                        .after(sync_fire_chunk_lod_from_snapshot),
                    crate::render::stall_substage_fire_build_view,
                    attrib_fire_build_view_after.after(build_fire_visual_frames_by_view),
                    sync_sim_fire_emitter_visual_from_frame.after(build_fire_visual_frames_by_view),
                    crate::render::stall_substage_fire_emitter_sync,
                    sync_atmosphere_diag_fire_instance_count.after(sync_sim_fire_emitter_visual_from_frame),
                    commit_fire_visual_snapshot.after(sync_atmosphere_diag_fire_instance_count),
                    crate::render::stall_substage_fire_commit,
                    // Close the BuildProfiles timer here — do NOT wait for Clusters/ProjectGpu or
                    // unrelated Update systems (world repr, minimap compositor) inflate `fire_pipeline_ms`.
                    attrib_fire_pipeline_after,
                )
                    .chain()
                    .in_set(FireVisualFrameSet::BuildProfiles),
            )
            .init_resource::<crate::render::fx_spine::view_fire_projection::FireViewOverride>()
            .add_systems(
                Update,
                // Voxel camera footprint + band for the tactical fire views (PixelWorld3D only).
                crate::render::fx_spine::view_fire_projection::publish_fire_view_override_from_pixel_world
                    .in_set(FireVisualFrameSet::BuildProfiles)
                    .before(sync_visible_fire_chunks_from_views)
                    .before(build_fire_visual_frames_by_view),
            )
            .add_systems(
                Update,
                build_fire_clusters_into_scratch.in_set(FireVisualFrameSet::BuildClusters),
            )
            .add_systems(
                Update,
                aggregate_fire_atmosphere_from_frame.in_set(FireVisualFrameSet::BuildAtmosphere),
            )
            .add_systems(
                Update,
                emit_fire_light_requests_from_cluster_scratch.in_set(FireVisualFrameSet::EmitLights),
            )
            .add_systems(
                Update,
                build_smoke_visual_extract.in_set(FireVisualFrameSet::EmitSmoke),
            )
            .add_systems(
                Update,
                (
                    // PERF-INSTR-VFX-001: bracket the fire-node CPU projection → `fire_project`.
                    attrib_fire_project_before,
                    run_render_projection_graph,
                    attrib_fire_project_after,
                )
                    .chain()
                    .in_set(FireVisualFrameSet::ProjectGpu),
            )
            .add_systems(
                Update,
                (
                    // PERF-INSTR-VFX-001: bracket the WorldFireParticleFrame build → `fire_particles`.
                    attrib_fire_particles_before,
                    emit_world_fire_particles_from_projection,
                    crate::render::fire_vfx::site_fire::append_site_fire_particles,
                    crate::render::fire_vfx::spill_fire::append_spill_fire_particles,
                    crate::render::fire_vfx::hot_equipment::append_hot_equipment_particles,
                    crate::render::fire_vfx::water_jets::append_water_jet_particles,
                    crate::render::fire_vfx::wreck_smoke::append_wreck_smoke_particles,
                    crate::render::fire_vfx::blast_dust::detect_collapse_dust,
                    crate::render::fire_vfx::blast_dust::append_blast_dust_particles,
                    crate::render::fire_vfx::blast_dust::append_truck_engine_smoke,
                    crate::render::particle_domains::append_exhaust_particles,
                    attrib_fire_particles_after,
                )
                    .chain()
                    .after(ExtractedCameraMetricsSet::Sync)
                    .in_set(FireVisualFrameSet::EmitParticles),
            )
            .add_systems(
                Update,
                crate::render::emit_domain_overlay_frame_from_projection
                    .in_set(FireVisualFrameSet::EmitDomainOverlays),
            );
    }
}

fn sim_has_display_chunk_heat(
    sim: &FireSimulationSnapshot,
    residency: Option<&crate::io::streaming::ChunkResidencyTable>,
) -> bool {
    sim.chunk_heat.iter().any(|h| {
        if h.heat < CHUNK_FIRE_OVERLAY_DISPLAY_MIN {
            return false;
        }
        residency.is_none_or(|table| crate::render::chunk_in_residency_table(h.chunk, table))
    })
}

/// Filtered overlay heat map — same contract as [`sync_shared_overlay_from_simulation`]:
/// max heat per chunk, [`CHUNK_FIRE_OVERLAY_DISPLAY_MIN`] floor, optional residency gate.
/// VT-4 agreement must hash this map (not raw max-of-all sim heat).
#[must_use]
pub fn build_chunk_fire_heat_overlay_map(
    sim: &FireSimulationSnapshot,
    residency: Option<&crate::io::streaming::ChunkResidencyTable>,
) -> HashMap<IVec2, f32> {
    let mut next = HashMap::new();
    for h in &sim.chunk_heat {
        if h.heat < CHUNK_FIRE_OVERLAY_DISPLAY_MIN {
            continue;
        }
        if let Some(table) = residency {
            if !crate::render::chunk_in_residency_table(h.chunk, table) {
                continue;
            }
        }
        let e = next.entry(h.chunk).or_insert(0.0);
        *e = f32::max(*e, h.heat);
    }
    next
}

pub fn sync_shared_overlay_from_simulation(
    sim: Res<FireSimulationSnapshot>,
    residency: Option<Res<crate::io::streaming::ChunkResidencyTable>>,
    coherence: Option<Res<crate::render::FireExtractDiagnostics>>,
    mut shared: ResMut<SharedOverlayFieldBuffers>,
    mut fire_playback: ResMut<crate::render::FirePlaybackStabilityStats>,
) {
    let _perf = crate::render::PerfScope::new("upd_fire_sync_overlay");
    if coherence.as_deref().is_some_and(|d| d.snapshot_unchanged) {
        if shared.stamp != sim.stamp {
            shared.stamp = sim.stamp;
        }
        return;
    }
    shared.stamp = sim.stamp;
    let residency = residency.as_deref();
    let mut next = build_chunk_fire_heat_overlay_map(&sim, residency);
    let sim_has_heat = sim_has_display_chunk_heat(&sim, residency);
    // PLAY-06c: one empty sim snapshot must not wipe overlay (minimap/world tint blink).
    if next.is_empty() && !shared.chunk_fire_heat.is_empty() {
        fire_playback.note_held_overlay_frame();
        return;
    }
    // MAP-BLINK-001 / PLAY-06d: sim still has burning chunks but overlay filter emptied (residency).
    if next.is_empty() && sim_has_heat && !shared.chunk_fire_heat.is_empty() {
        fire_playback.note_held_overlay_frame();
        return;
    }
    fire_playback.held_empty_snapshot_frames = 0;
    // MAP-BLINK-001: cold-start ramp — soften first overlay revision bumps (operator pop-in).
    if shared.chunk_fire_heat.is_empty() && !next.is_empty() {
        let frames = fire_playback.overlay_warmup_frames;
        if frames < crate::render::pipelines::overlay_field_buffers::OVERLAY_WARMUP_BLEND_FRAMES {
            let alpha = (frames as f32 + 1.0)
                / crate::render::pipelines::overlay_field_buffers::OVERLAY_WARMUP_BLEND_FRAMES as f32;
            for heat in next.values_mut() {
                *heat *= alpha;
            }
            fire_playback.note_overlay_warmup_frame();
        }
    } else if !next.is_empty() {
        fire_playback.overlay_warmup_frames =
            crate::render::FirePlaybackStabilityStats::OVERLAY_WARMUP_BLEND_FRAMES;
    }
    fire_playback.note_overlay_frame(next.len());
    if chunk_fire_heat_maps_differ(&shared.chunk_fire_heat, &next) {
            shared.chunk_fire_heat = next;
            shared.bump();
    }
}

fn sync_sim_fire_emitter_visual_from_frame(
    coherence: Option<Res<crate::render::FireExtractDiagnostics>>,
    by_view: Res<FireVisualFramesByView>,
    mut sim_fire: ResMut<SimFireEmitterVisualExtract>,
) {
    if coherence.as_deref().is_some_and(|d| d.snapshot_unchanged) {
        return;
    }
    let frame = tactical_fire_visual(by_view.as_ref());
    sim_fire.instances.clear();
    sim_fire.instances.reserve(frame.instances.len());
    for row in &frame.instances {
        sim_fire.instances.push(row.to_fire_emitter_gpu());
    }
}

fn sync_atmosphere_diag_fire_instance_count(
    by_view: Res<FireVisualFramesByView>,
    mut diag: ResMut<AtmosphereDiagnostics>,
) {
    let frame = tactical_fire_visual(by_view.as_ref());
    diag.last_emitter_extract_count = frame.instances.len();
}

fn fire_extract_input_fingerprint(
    runtime: &FireChunkRuntime,
    residency_cells: u32,
    ecology: Option<&crate::systems::fire::FireEcologyStats>,
) -> crate::render::FireExtractInputFingerprint {
    let mut active_digest = 0u64;
    for c in runtime.chunks.values() {
        if c.active || c.visual_active {
            active_digest ^= (c.coord.x as u64)
                .wrapping_mul(0x9e37_79b9_7f4a_7c15)
                ^ (c.coord.y as u64)
                    .wrapping_mul(0xc2b2_ae3d_27d4_eb4f)
                    .rotate_left(11)
                ^ (c.max_heat.to_bits() as u64).rotate_left(23);
        }
    }
    // Sim side: a cell igniting, burning or cooling anywhere moves the frame means.
    let sim_heat_fuel = ecology.map_or(0, |e| {
        (u64::from(e.mean_heat.to_bits()) << 32) | u64::from(e.mean_fuel.to_bits())
    });
    crate::render::FireExtractInputFingerprint {
        runtime_len: runtime.chunks.len() as u32,
        active_digest,
        residency_cells,
        sim_heat_fuel,
    }
}

#[inline]
fn fire_extract_env_full_override() -> bool {
    std::env::var("FIRE_EXTRACT_FULL")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn should_fire_extract_full_reconcile(
    residency_cells: u32,
    index: &crate::render::ChunkFireEntityIndex,
    clock: &crate::render::FireExtractClock,
    sim_secs: f64,
    harness: bool,
) -> bool {
    if fire_extract_env_full_override() {
        return true;
    }
    if residency_cells == 0 {
        return true;
    }
    if index.revision != clock.last_index_revision {
        return true;
    }
    let interval = if harness { 60.0 } else { 30.0 };
    clock.last_full_reconcile_sim_secs <= 0.0
        || sim_secs - clock.last_full_reconcile_sim_secs >= interval
}

/// Per-cell stand codes when the stand snapshot covers this chunk, else `None` (harnesses, chunks
/// not yet seeded). The stand code is the one burning truth shared with the vegetation draw.
#[must_use]
fn stand_burn_codes(stand: Option<&ChunkCellStand>, cells: usize) -> Option<&[u8]> {
    stand
        .filter(|s| s.is_seeded() && s.render.len() == cells)
        .map(|s| &s.render[..])
}

/// Burn stage of one overlay cell for the fire visuals. With stand codes the cell burns exactly
/// where the vegetation draw shows `CELL_BURNING` (a burnt-out cell emits no flame or ember; its
/// smoke tail comes from the emitter memory). Without codes the overlay alone decides.
#[must_use]
fn cell_flame_stage(
    codes: Option<&[u8]>,
    idx: usize,
    heat: f32,
    fuel: f32,
    burn_hold: u16,
) -> BurnStage {
    if codes.is_some_and(|c| c.get(idx).copied() != Some(CELL_BURNING)) {
        return BurnStage::Out;
    }
    BurnStage::classify(heat, fuel, burn_hold)
}

#[allow(clippy::too_many_arguments)]
/// The chunk's light as the view shows it: with reduced motion at its unflickered strength.
fn shown_emission(em: Option<&SimFireLightEmission>, still: bool) -> Option<SimFireLightEmission> {
    em.map(|em| {
        let mut shown = *em;
        if still {
            shown.current_intensity = shown.base_intensity;
        }
        shown
    })
}

fn ingest_fire_chunk_row(
    chunk: &Chunk,
    matrix: &ChunkCellMatrix,
    overlay: Option<&ChunkFireOverlay>,
    stand: Option<&ChunkCellStand>,
    fire: &ChunkSurfaceFire,
    em: Option<&SimFireLightEmission>,
    smoke: Option<&ChunkSmokeField>,
    prof: Option<&ChunkFuelProfile>,
    eco: Option<&ChunkEcology>,
    wx: Option<&ChunkWeather>,
    mat_chunk: Option<&MaterializedChunk>,
    coord: ChunkCoord,
    prev: &HashMap<ChunkCoord, FireChunk>,
    tick_u32: u32,
    slab_fire_extract: bool,
    substrate: Option<&crate::substrate::WorldSubstrateRegistry>,
    sim: &mut FireSimulationSnapshot,
    runtime: &mut FireChunkRuntime,
    report: &mut crate::render::FireExtractFrameReport,
) {
    let slab_heat = if slab_fire_extract {
        substrate
            .map(|reg| crate::substrate::slab_surface_heat(reg, chunk.coord))
    } else {
        None
    };
    let mut quick_heat = fire.heat.max(slab_heat.unwrap_or(0.0));
    if let Some(ovl) = overlay {
        if !ovl.heat.is_empty() {
            quick_heat = quick_heat.max(ovl.heat.iter().copied().fold(0.0_f32, f32::max));
        }
    }
    let was_warm = prev
        .get(&coord)
        .is_some_and(|p| p.visual_active || p.active);
    if quick_heat <= FIRE_SIM_CHUNK_ACTIVE_EPS && !was_warm {
        report.chunks_fast_path = report.chunks_fast_path.saturating_add(1);
        runtime.chunks.insert(
            coord,
            FireChunk {
                coord,
                active: false,
                visual_active: false,
                heat_sum: quick_heat,
                max_heat: quick_heat,
                last_active_tick: prev
                    .get(&coord)
                    .map(|p| p.last_active_tick)
                    .unwrap_or(0),
                dirty: false,
            },
        );
        return;
    }
    report.chunks_profiled = report.chunks_profiled.saturating_add(1);
    let profile = infer_fire_emission_profile(
        chunk,
        fire,
        overlay,
        em,
        smoke,
        eco,
        prof,
        wx,
        matrix,
        mat_chunk,
        slab_heat,
    );
    let mut instances_written = 0usize;
    let stand_codes = stand_burn_codes(stand, matrix.water.len());
    if let Some(ovl) = overlay {
        let sx = matrix.size.x as usize;
        if sx > 0 && ovl.heat.len() == sx * matrix.size.y as usize {
            for (idx, &cell_heat) in ovl.heat.iter().enumerate() {
                if cell_heat < FIRE_VISUAL_ACTIVE_HEAT_EPS {
                    continue;
                }
                // Fire event = heat with fuel still burning, or burn-hold residue after fuel drop.
                // Empty water has neither — a ship/building on water carries fuel and passes.
                let cell_fuel = ovl.fuel.get(idx).copied().unwrap_or(0.0);
                let burn_hold = ovl.burn_hold.get(idx).copied().unwrap_or(0);
                if cell_fuel <= 0.0 && burn_hold == 0 {
                    continue;
                }
                let cell_xy = crate::terrain::generation::chunk_cell_world_center(
                    chunk.coord,
                    matrix.size,
                    idx,
                );
                // Burn stage (ignition -> flaming -> smouldering -> out) shapes what the cell
                // emits: embers need flames, smouldering cells mostly smoke. The chunk profile
                // carries chunk-wide ember/smoke scalars; scale them to this cell.
                let stage = cell_flame_stage(stand_codes, idx, cell_heat, cell_fuel, burn_hold);
                if stage == BurnStage::Out {
                    continue;
                }
                let em = stage.emission();
                let cell_smoke = ovl.smoke.get(idx).copied().unwrap_or(0.0);
                let mut cell_profile = profile;
                cell_profile.heat = cell_heat;
                cell_profile.world_pos = Vec3::new(cell_xy.x, cell_xy.y, 0.0);
                let heat_ratio = (cell_heat / profile.heat.max(1e-3)).clamp(0.0, 1.0);
                cell_profile.ember_rate =
                    (profile.ember_rate * heat_ratio).max(0.2 * cell_heat) * em.ember;
                cell_profile.smoke_density = ((cell_smoke * 0.6
                    + profile.smoke_density * 0.4 * heat_ratio)
                    .max(0.15 * cell_heat)
                    * em.smoke)
                    .clamp(0.0, 1.0);
                sim.instances
                    .push(FireVisualGpuInstance::from(&cell_profile));
                instances_written += 1;
            }
        }
    }
    // No geographic water cull: sparks follow fire events. Chunk-center fallback only when
    // the scalar surface fire still has fuel (avoids inventing sparks over empty ocean).
    // With stand codes the cells decide: a chunk whose cells are all burnt out must not invent a
    // flame at its centre from the lingering scalar surface fire.
    if instances_written == 0
        && stand_codes.is_none()
        && profile.heat > FIRE_VISUAL_ACTIVE_HEAT_EPS
        && fire.fuel > 0.0
    {
        sim.instances.push(FireVisualGpuInstance::from(&profile));
        instances_written = 1;
    }
    report.instances_written = report
        .instances_written
        .saturating_add(instances_written as u32);
    let coord = profile.chunk_coord;
    sim.chunk_heat.push(ChunkFireHeat {
        chunk: coord,
        heat: profile.heat,
        smoke: profile.smoke_density,
    });
    report.chunk_heat_written = report.chunk_heat_written.saturating_add(1);

    let visual_active = profile.heat > FIRE_VISUAL_ACTIVE_HEAT_EPS;
    let active = profile.heat > FIRE_SIM_CHUNK_ACTIVE_EPS;
    let last_active_tick = if active {
        tick_u32
    } else {
        prev.get(&coord).map(|p| p.last_active_tick).unwrap_or(0)
    };
    let dirty = prev
        .get(&coord)
        .map(|p| {
            (p.max_heat - profile.heat).abs() > 1e-4
                || p.visual_active != visual_active
                || (p.heat_sum - profile.heat).abs() > 1e-4
        })
        .unwrap_or(true);

    runtime.chunks.insert(
        coord,
        FireChunk {
            coord,
            active,
            visual_active,
            heat_sum: profile.heat,
            max_heat: profile.heat,
            last_active_tick,
            dirty,
        },
    );
}

fn apply_fire_neighbor_glow_and_rim_decay(
    runtime: &mut FireChunkRuntime,
    tick_u32: u32,
    glow_domain: Option<&rustc_hash::FxHashSet<ChunkCoord>>,
) {
    const NEIGHBOR: [IVec2; 4] = [
        IVec2::new(1, 0),
        IVec2::new(-1, 0),
        IVec2::new(0, 1),
        IVec2::new(0, -1),
    ];
    let in_domain = |c: ChunkCoord| glow_domain.is_none_or(|d| d.contains(&c));

    let mut neighbor_glow: Vec<ChunkCoord> = Vec::new();
    for (&c, ch) in &runtime.chunks {
        if !in_domain(c) || ch.visual_active {
            continue;
        }
        for d in &NEIGHBOR {
            let n = c + *d;
            if runtime
                .chunks
                .get(&n)
                .is_some_and(|x| x.max_heat > FIRE_VISUAL_ACTIVE_HEAT_EPS)
            {
                neighbor_glow.push(c);
                break;
            }
        }
    }
    for c in neighbor_glow {
        if let Some(ch) = runtime.chunks.get_mut(&c) {
            if ch.max_heat <= FIRE_VISUAL_ACTIVE_HEAT_EPS {
                ch.visual_active = true;
                ch.last_active_tick = tick_u32;
                ch.dirty = true;
            }
        }
    }

    const RIM_VISUAL_HOLD_TICKS: u32 = 12;
    #[derive(Clone, Copy)]
    enum RimDecayOp {
        RefreshTick,
        ClearVisual,
    }
    let mut decay_ops: Vec<(ChunkCoord, RimDecayOp)> = Vec::new();
    for (&coord, ch) in &runtime.chunks {
        if !in_domain(coord) || ch.max_heat > FIRE_VISUAL_ACTIVE_HEAT_EPS || !ch.visual_active {
            continue;
        }
        let neighbor_hot = NEIGHBOR.iter().any(|d| {
            runtime
                .chunks
                .get(&(coord + *d))
                .map(|n| n.max_heat > FIRE_VISUAL_ACTIVE_HEAT_EPS)
                .unwrap_or(false)
        });
        if neighbor_hot {
            decay_ops.push((coord, RimDecayOp::RefreshTick));
        } else if tick_u32.saturating_sub(ch.last_active_tick) > RIM_VISUAL_HOLD_TICKS {
            decay_ops.push((coord, RimDecayOp::ClearVisual));
        }
    }
    for (coord, op) in decay_ops {
        if let Some(ch) = runtime.chunks.get_mut(&coord) {
            match op {
                RimDecayOp::RefreshTick => {
                    ch.last_active_tick = tick_u32;
                    ch.dirty = true;
                }
                RimDecayOp::ClearVisual => {
                    ch.visual_active = false;
                    ch.dirty = true;
                }
            }
        }
    }
}

/// Bundles overlay + dirty queue for fire extract cadence (Bevy param limit).
#[derive(SystemParam)]
pub struct FireExtractOverlayInputs<'w> {
    ecology: Option<Res<'w, crate::systems::fire::FireEcologyStats>>,
    overlay: Option<Res<'w, crate::render::SharedOverlayFieldBuffers>>,
    dirty_queue: Res<'w, crate::render::FireExtractDirtyQueue>,
    test_scene: Option<Res<'w, crate::engine::ActiveTestScene>>,
    hitch: Option<Res<'w, crate::render::FrameHitchLog>>,
}

/// Sim clock + extract cadence / diagnostics (one timing domain).
#[derive(SystemParam)]
pub struct FireExtractTiming<'w> {
    tick: Res<'w, crate::systems::sim_control::SimTick>,
    sim_time: Res<'w, crate::systems::sim_control::SimTimeMicros>,
    time: Res<'w, Time>,
    cadence: Res<'w, crate::render::FireExtractCadence>,
    clock: ResMut<'w, crate::render::FireExtractClock>,
    extract_diag: ResMut<'w, crate::render::FireExtractDiagnostics>,
}

/// Snapshot + chunk runtime writers for the fire extract path.
#[derive(SystemParam)]
pub struct FireExtractState<'w> {
    sim: ResMut<'w, FireSimulationSnapshot>,
    runtime: ResMut<'w, FireChunkRuntime>,
    index: Res<'w, crate::render::ChunkFireEntityIndex>,
}

/// Optional world presence / spike gates for extract scan scope.
#[derive(SystemParam)]
pub struct FireExtractPresence<'w> {
    launch: Option<Res<'w, crate::engine::EngineLaunchArgs>>,
    ecs_retire: Option<Res<'w, crate::substrate::EcsRetireState>>,
    substrate: Option<Res<'w, crate::substrate::WorldSubstrateRegistry>>,
    residency: Option<Res<'w, crate::io::streaming::ChunkResidencyTable>>,
    spike_guard: Option<Res<'w, crate::engine::UxFrameSpikeGuard>>,
}

pub fn extract_fire_simulation_snapshot(
    timing: FireExtractTiming,
    state: FireExtractState,
    overlay_inputs: FireExtractOverlayInputs,
    presence: FireExtractPresence,
    motion: Option<Res<ReducedMotionSettings>>,
    q: Query<(
        &Chunk,
        &ChunkCellMatrix,
        Option<&ChunkFireOverlay>,
        Option<&ChunkCellStand>,
        &ChunkSurfaceFire,
        // Optional: present only while the chunk's scalar surface fire is hot. Burning cells
        // (`ChunkFireOverlay`) must reach the visual frame without it.
        Option<&SimFireLightEmission>,
        Option<&ChunkSmokeField>,
        Option<&ChunkFuelProfile>,
        Option<&ChunkEcology>,
        Option<&ChunkWeather>,
        Option<&MaterializedChunk>,
    )>,
) {
    let FireExtractTiming {
        tick,
        sim_time,
        time,
        cadence,
        mut clock,
        mut extract_diag,
    } = timing;
    let FireExtractState {
        mut sim,
        mut runtime,
        index,
    } = state;
    let FireExtractPresence {
        launch,
        ecs_retire,
        substrate,
        residency,
        spike_guard,
    } = presence;

    let extract_started = std::time::Instant::now();
    let mut report = crate::render::FireExtractFrameReport {
        min_interval_secs: cadence.min_interval_secs,
        ..Default::default()
    };
    // PERF-INSTR-VFX-001: name the fire-sim ECS snapshot scan separately from the per-view rebuild
    // (`fire_build_view`) so an idle frame where this scan is the cost lands on a named line.
    let _perf = crate::render::PerfScope::new("upd_fire_sim_snapshot");
    let stamp = crate::systems::sim_control::SimStepStamp::from_tick(*tick, *sim_time);
    extract_diag.snapshot_unchanged = false;

    let now = time.elapsed_secs();
    let tick_changed = clock.last_tick != tick.0;
    report.tick_changed = tick_changed;
    // Treat prior hitch/stall like a UX spike so extract backs off instead of stacking cost.
    let hitch_backoff = overlay_inputs.hitch.as_ref().is_some_and(|h| {
        h.this_frame.is_some() || h.last_frame_ms >= crate::render::STALL_MS * 0.5
    });
    let spike_active =
        spike_guard.as_deref().is_some_and(|g| g.spike_active) || hitch_backoff;
    report.spike_active = spike_active;
    let min_interval = cadence.effective_min_interval_secs(spike_active);
    report.min_interval_secs = min_interval;
    let interval_elapsed =
        (now - clock.last_full_extract_secs).max(0.0) >= min_interval;
    report.interval_elapsed = interval_elapsed;
    let overlay_revision = overlay_inputs
        .overlay
        .as_ref()
        .map(|o| o.revision)
        .unwrap_or(0);
    let overlay_dirty = overlay_revision != clock.last_overlay_revision;
    let residency_dirty = !overlay_inputs.dirty_queue.coords.is_empty();
    report.overlay_dirty = overlay_dirty;
    report.residency_dirty = residency_dirty;
    let test_fire_loose = launch
        .as_ref()
        .is_some_and(|l| l.visual_tactical_vfx_proof())
        || overlay_inputs
            .test_scene
            .as_ref()
            .is_some_and(|s| s.0.seeds_fire_overlay());
    let cadence_due = test_fire_loose
        || crate::render::fire_extract_cadence_due(
            &clock,
            &cadence,
            now,
            tick_changed,
            spike_active,
            overlay_dirty,
            residency_dirty,
        );
    report.cadence_due = cadence_due;

    if !cadence_due {
        report.cadence_skipped = true;
        report.extract_ms = extract_started.elapsed().as_secs_f32() * 1000.0;
        sim.stamp = stamp;
        clock.last_tick = tick.0;
        extract_diag.snapshot_unchanged = true;
        extract_diag.last = report;
        return;
    }

    let residency_cells = residency
        .as_ref()
        .map(|t| t.entries.len() as u32)
        .unwrap_or(0);
    let input_fingerprint =
        fire_extract_input_fingerprint(&runtime, residency_cells, overlay_inputs.ecology.as_deref());

    // Fingerprint skip is safe even during UX spike — spike throttling above already caps cadence;
    // blocking skip here caused a death spiral (~250ms frames → spike latch → full ECS scan every
    // cadence tick → never recover). Never skip before the first successful extract (default
    // fingerprint matches an empty runtime).
    if clock.last_full_extract_secs > 0.0
        && input_fingerprint == clock.last_input_fingerprint
        && !test_fire_loose
    {
        report.cadence_skipped = true;
        report.fingerprint_skipped = true;
        report.extract_ms = extract_started.elapsed().as_secs_f32() * 1000.0;
        sim.stamp = stamp;
        clock.last_tick = tick.0;
        extract_diag.snapshot_unchanged = true;
        extract_diag.last = report;
        return;
    }

    sim.stamp = stamp;

    clock.last_tick = tick.0;
    clock.last_full_extract_secs = now;
    clock.last_input_fingerprint = input_fingerprint;
    clock.last_overlay_revision = overlay_revision;
    report.ran_full_scan = true;

    let sim_secs = sim_time.0 as f64 / 1_000_000.0;
    let harness = launch
        .as_ref()
        .is_some_and(|l| l.full_capture_active());
    let full_reconcile = should_fire_extract_full_reconcile(
        residency_cells,
        &index,
        &clock,
        sim_secs,
        harness,
    );
    report.full_reconcile = full_reconcile;
    report.bounded_path = !full_reconcile;
    report.index_len = index.len().min(u32::MAX as usize) as u32;
    report.residency_len = residency_cells;

    if residency_cells == 0 && tick.0 > 120 && !clock.empty_residency_warned {
        clock.empty_residency_warned = true;
        bevy::log::warn!(
            target: "fire_visual_extract",
            tick = tick.0,
            "fire extract: ChunkResidencyTable empty after sim entry — using full reconcile fallback"
        );
    }

    let prev_snapshot = sim.clone();
    let scan_set = build_fire_extract_scan_set(
        residency.as_deref(),
        &runtime,
        &prev_snapshot,
        &overlay_inputs.dirty_queue,
        full_reconcile,
    );
    report.scan_set_len = if full_reconcile {
        q.iter().len().min(u32::MAX as usize) as u32
    } else {
        scan_set.len().min(u32::MAX as usize) as u32
    };

    let still = motion_still(motion.as_deref());
    let tick_u32 = tick.0.min(u64::from(u32::MAX)) as u32;
    let residency_table = residency.as_ref();
    let scope_residency = cadence.residency_scoped
        && residency_table.is_some_and(|t| !t.entries.is_empty());
    report.residency_scoped = scope_residency;

    let slab_fire_extract = ecs_retire
        .as_ref()
        .is_some_and(|r| r.cutover_complete && !r.hybrid_fire_authoritative)
        && substrate.is_some();

    if full_reconcile {
        sim.instances.clear();
        sim.chunk_heat.clear();
        let prev = std::mem::take(&mut runtime.chunks);

        for (chunk, matrix, overlay, stand, fire, em, smoke, prof, eco, wx, mat_chunk) in &q {
            report.chunks_iterated = report.chunks_iterated.saturating_add(1);
            let coord = chunk.coord;
            if scope_residency && !test_fire_loose {
                let in_residency = residency_table
                    .is_some_and(|t| crate::render::chunk_in_residency_table(coord, t));
                let was_active = prev
                    .get(&coord)
                    .is_some_and(|p| p.visual_active || p.active);
                if !in_residency && !was_active {
                    continue;
                }
            }
            ingest_fire_chunk_row(
                chunk,
                matrix,
                overlay,
                stand,
                fire,
                shown_emission(em, still).as_ref(),
                smoke,
                prof,
                eco,
                wx,
                mat_chunk,
                coord,
                &prev,
                tick_u32,
                slab_fire_extract,
                substrate.as_deref(),
                &mut sim,
                &mut runtime,
                &mut report,
            );
        }
        apply_fire_neighbor_glow_and_rim_decay(&mut runtime, tick_u32, None);
        clock.last_full_reconcile_sim_secs = sim_secs;
        clock.last_index_revision = index.revision;
    } else {
        let prev = runtime.chunks.clone();
        let glow_domain = fire_extract_glow_domain(&scan_set);
        for coord in &scan_set {
            sim.remove_chunk_rows(*coord);
            let Some(entity) = index.by_coord.get(coord) else {
                runtime.chunks.remove(coord);
                continue;
            };
            let Ok((
                chunk,
                matrix,
                overlay,
                stand,
                fire,
                em,
                smoke,
                prof,
                eco,
                wx,
                mat_chunk,
            )) = q.get(*entity)
            else {
                continue;
            };
            report.chunks_iterated = report.chunks_iterated.saturating_add(1);
            ingest_fire_chunk_row(
                chunk,
                matrix,
                overlay,
                stand,
                fire,
                shown_emission(em, still).as_ref(),
                smoke,
                prof,
                eco,
                wx,
                mat_chunk,
                *coord,
                &prev,
                tick_u32,
                slab_fire_extract,
                substrate.as_deref(),
                &mut sim,
                &mut runtime,
                &mut report,
            );
        }
        apply_fire_neighbor_glow_and_rim_decay(&mut runtime, tick_u32, Some(&glow_domain));
    }

    report.runtime_chunks = runtime.chunks.len().min(u32::MAX as usize) as u32;
    report.extract_ms = extract_started.elapsed().as_secs_f32() * 1000.0;
    if report.extract_ms > 16.0 {
        bevy::log::info!(
            target: "fire_visual_extract",
            bounded = report.bounded_path,
            scan_set = report.scan_set_len,
            residency = report.residency_len,
            index = report.index_len,
            chunks_iterated = report.chunks_iterated,
            extract_ms = report.extract_ms,
            full_reconcile = report.full_reconcile,
            "fire extract slow frame"
        );
    }
    extract_diag.last = report;
}

fn build_fire_clusters_into_scratch(
    coherence: Res<crate::render::FireExtractDiagnostics>,
    by_view: Res<FireVisualFramesByView>,
    mut scratch: ResMut<FireClusterScratch>,
) {
    if coherence.snapshot_unchanged {
        return;
    }
    let frame = tactical_fire_visual(by_view.as_ref());
    scratch.clusters.clear();
    let samples: Vec<VisFireLightSample> = frame
        .instances
        .iter()
        .map(FireVisualGpuInstance::cluster_emission)
        .collect();
    let (clusters, _cap_stats) = build_fire_light_clusters_screen_capped(
        &samples,
        FIRE_LIGHT_SCREEN_TILE_SIZE,
        FIRE_LIGHT_PER_SCREEN_TILE_CAP,
    );
    scratch.clusters = clusters;
    scratch.cpu_light_instances_sampled = samples.len() as u32;
    scratch.cpu_light_clusters = scratch.clusters.len() as u32;
}

fn aggregate_fire_atmosphere_from_frame(
    coherence: Option<Res<crate::render::FireExtractDiagnostics>>,
    mut agg: ResMut<FireAtmosphereAggregate>,
    by_view: Res<FireVisualFramesByView>,
) {
    if coherence.as_deref().is_some_and(|d| d.snapshot_unchanged) {
        return;
    }
    let frame = tactical_fire_visual(by_view.as_ref());
    if frame.instances.is_empty() {
        *agg = FireAtmosphereAggregate::default();
        return;
    }
    let n = frame.instances.len() as f32;
    let mut total_smoke = 0f32;
    let mut mean_color = Vec3::ZERO;
    let mut heat_energy = 0f32;
    let mut ember = 0f32;
    let mut vis = 0f32;
    for row in &frame.instances {
        total_smoke += row.smoke_ember_vis_priority.x;
        mean_color += row.smoke_color_toxic.xyz();
        heat_energy += row.heat() * row.luminosity().max(0.01);
        ember += row.smoke_ember_vis_priority.y;
        vis += row.smoke_ember_vis_priority.z;
    }
    agg.smoke_density = (total_smoke / n).clamp(0.0, 1.0);
    agg.smoke_color = (mean_color / n.max(1.0)).clamp(Vec3::ZERO, Vec3::ONE);
    agg.heat_energy = heat_energy;
    agg.ember_density = (ember / n).clamp(0.0, 1.0);
    agg.visibility_loss = (vis / n).clamp(0.0, 1.0);
}

const LUMINOSITY_TO_POINTLIGHT: f32 = 24_000.0;

fn emit_fire_light_requests_from_cluster_scratch(
    mut extract_diag: ResMut<crate::render::FireExtractDiagnostics>,
    scratch: Res<FireClusterScratch>,
    mut writer: MessageWriter<RequestLocalLight>,
    motion: Option<Res<ReducedMotionSettings>>,
) {
    // The light pool holds only this frame's requests, so a steady light is asked for every frame.
    if extract_diag.snapshot_unchanged && !motion_still(motion.as_deref()) {
        return;
    }
    let cluster_count = scratch.clusters.len() as u32;
    for cluster in &scratch.clusters {
        writer.write(cluster_to_request(cluster));
    }
    extract_diag.last.cpu_light_instances_sampled = scratch.cpu_light_instances_sampled;
    extract_diag.last.cpu_light_clusters = scratch.cpu_light_clusters;
    extract_diag.last.cpu_light_requests = cluster_count;
}

fn cluster_to_request(cluster: &FireLightCluster) -> RequestLocalLight {
    let color = match cluster.dominant_type {
        FireLightType::Forest => Color::srgb(1.0, 0.42, 0.18),
        FireLightType::Fuel => Color::srgb(1.0, 0.55, 0.25),
        FireLightType::Chemical => Color::srgb(0.4, 1.0, 0.3),
        FireLightType::Electrical => Color::srgb(0.6, 0.8, 1.0),
        FireLightType::Structure => Color::srgb(1.0, 0.35, 0.12),
    };

    let intensity = cluster.total_luminosity.max(0.05)
        * LUMINOSITY_TO_POINTLIGHT
        * (cluster.member_count as f32).sqrt().max(1.0);
    let range = 80.0 + cluster.radius * 1.8;
    let priority = cluster.total_heat + cluster.member_count as f32 * 0.25;
    let flicker_phase = cluster.centroid.x * 0.013;
    let flicker_strength = 0.03 + cluster.total_heat * 0.05;

    RequestLocalLight {
        position: cluster.centroid,
        color,
        intensity,
        range,
        priority,
        category: LightCategory::Fire,
        flicker_phase,
        flicker_strength,
    }
}

#[cfg(test)]
mod vt1_full_world_fire_extract_tests {
    //! VT-1 (`visual-test-matrix-upgrade`): fire visual rows must span **multiple chunks** in world space,
    //! catching chunk-index collapse or local-space bugs that show up as “everything in one square”.

    use super::FireVisualFramePlugin;
    use crate::render::extraction::{
        RenderProjectionGraph, CLUSTERED_FIRE_INSTANCE_CAP,
    };
    use crate::render::{tactical_fire_visual, FireVisualFramesByView};
    use crate::gui::{
        build_representation_inputs, build_representation_result, LodInputs, LodZoneRegistry,
        RepresentationResult, ViewCameraState, ViewId, ViewInstance, ViewInteractionState,
        ViewManager, ViewRenderPolicy, ViewRenderTarget, VisualBudgetSettings,
        VisualCadence, WorldLodBand, WorldLodMap, WorldLodPolicyEngine, WorldRepresentationFrame,
    };
    use crate::render::pipelines::light::RequestLocalLight;
    use crate::render::SharedOverlayFieldBuffersPlugin;
    use crate::systems::atmosphere::AtmosphereDiagnostics;
    use crate::systems::fire::{ChunkFireOverlay, ChunkSurfaceFire, FireLightEmission};
    use crate::terrain::generation::{Chunk, ChunkCellMatrix};
    use bevy::math::{IVec2, UVec2};
    use bevy::prelude::*;

    use crate::engine::BaseState;
    use crate::render::ExtractedCameraMetrics;
    use bevy::state::app::StatesPlugin;

    fn fire_visual_test_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin));
        app.insert_state(BaseState::Simulation);
        app.add_message::<RequestLocalLight>();
        app.add_plugins(SharedOverlayFieldBuffersPlugin);
        app.init_resource::<AtmosphereDiagnostics>();
        app.init_resource::<ExtractedCameraMetrics>();
        app.init_resource::<crate::systems::sim_control::SimTick>();
        app.init_resource::<crate::systems::sim_control::SimTimeMicros>();
        app.init_resource::<WorldLodMap>();
        app.init_resource::<WorldRepresentationFrame>();
        app.init_resource::<RepresentationResult>();
        // FireVisualFramePlugin pulls in the exhaust particle domain, which reads the site operating frame.
        app.init_resource::<crate::presentation::SiteOperatingFrame>();
        app.add_plugins(FireVisualFramePlugin);
        app
    }

    fn insert_operational_view_manager(world: &mut World) {
        let render_policy = ViewRenderPolicy {
            lod_band: WorldLodBand::Operational,
            ..Default::default()
        };
        let camera = ViewCameraState {
            translation: Vec2::ZERO,
            zoom: 0.25,
            rotation: 0.0,
        };
        let projection = camera.to_projection();
        let viewport = Rect::from_corners(Vec2::ZERO, Vec2::new(8192.0, 8192.0));
        let mut manager = ViewManager::default();
        for id in [ViewId::WorldMain, ViewId::SimulationMap] {
            manager.views.insert(
                id,
                ViewInstance {
                    id,
                    camera_entity: Entity::PLACEHOLDER,
                    render_target: ViewRenderTarget::PrimaryWindow,
                    camera,
                    projection: projection.clone(),
                    interaction_state: ViewInteractionState::default(),
                    viewport_rect: viewport,
                    render_policy: render_policy.clone(),
                },
            );
        }
        world.insert_resource(manager);
    }

    fn sample_emitter() -> FireLightEmission {
        FireLightEmission {
            radius: 120.0,
            base_intensity: 1.0,
            current_intensity: 1.0,
            flicker_strength: 0.1,
            flicker_phase: 0.0,
            extract_priority: 1.0,
        }
    }

    fn sync_representation_policy(world: &mut World) {
        let mut frame = world.resource::<WorldRepresentationFrame>().clone();
        let band = frame.global_band();
        frame.visibility = crate::gui::visibility_for_band(band);
        frame.resolution = crate::gui::resolution_for_band(band);
        let sim = *world.resource::<crate::systems::sim_control::SimTick>();
        let micros = *world.resource::<crate::systems::sim_control::SimTimeMicros>();
        let stamp = crate::systems::sim_control::SimStepStamp::from_tick(sim, micros);
        let budgets = VisualBudgetSettings::default();
        let inputs = build_representation_inputs(
            &Default::default(),
            &LodZoneRegistry::default(),
            &budgets,
            &VisualCadence::from(&budgets),
            stamp,
        );
        *world.resource_mut::<RepresentationResult>() =
            build_representation_result(&frame, &inputs);
    }

    #[test]
    fn reduced_motion_lights_a_fire_at_its_unflickered_strength() {
        let luminosity = |enabled: bool, base: f32| {
            let mut app = fire_visual_test_app();
            app.insert_resource(crate::gui::ReducedMotionSettings { enabled });
            insert_operational_view_manager(app.world_mut());
            let entity = spawn_burning_chunk(&mut app);
            app.world_mut().entity_mut(entity).insert(FireLightEmission {
                base_intensity: base,
                // A flicker crest on top of the fire's own strength.
                current_intensity: base * 1.4,
                ..sample_emitter()
            });
            sync_representation_policy(app.world_mut());
            app.update();
            let by_view = app.world().resource::<FireVisualFramesByView>();
            let shown = tactical_fire_visual(by_view).instances[0].luminosity();
            shown
        };
        let steady = luminosity(true, 1.0);
        assert!((luminosity(false, 1.0) - steady * 1.4).abs() < 1e-4, "it flickers with the option off");
        assert!((luminosity(true, 2.0) - steady * 2.0).abs() < 1e-4, "a bigger fire still shines brighter");
    }

    fn spawn_burning_chunk(app: &mut App) -> Entity {
        let cell = UVec2::new(4, 4);
        let n = (cell.x * cell.y) as usize;
        app.world_mut()
            .spawn((
                Chunk { coord: IVec2::ZERO },
                ChunkCellMatrix::new(cell),
                ChunkSurfaceFire { heat: 0.85, fuel: 0.8 },
                ChunkFireOverlay {
                    heat: vec![0.85; n],
                    fuel: vec![0.8; n],
                    smoke: vec![0.0; n],
                    toxic: vec![0.0; n],
                    burn_hold: vec![0; n],
                },
            ))
            .id()
    }

    #[test]
    fn reduced_motion_keeps_the_fire_light_between_extracts() {
        for (enabled, expected) in [(false, 0), (true, 1)] {
            let mut app = App::new();
            app.add_message::<RequestLocalLight>()
                .insert_resource(crate::gui::ReducedMotionSettings { enabled })
                .insert_resource(crate::render::FireExtractDiagnostics {
                    snapshot_unchanged: true,
                    ..Default::default()
                })
                .insert_resource(super::FireClusterScratch {
                    clusters: vec![crate::render::lighting::FireLightCluster {
                        centroid: Vec3::ZERO,
                        radius: 120.0,
                        total_heat: 0.8,
                        total_luminosity: 1.0,
                        smoke_density: 0.0,
                        dominant_type: crate::render::lighting::FireLightType::Forest,
                        member_count: 1,
                    }],
                    ..Default::default()
                })
                .add_systems(Update, super::emit_fire_light_requests_from_cluster_scratch);
            app.update();
            let requests = app.world().resource::<Messages<RequestLocalLight>>();
            let sent = requests.get_cursor().read(requests).count();
            assert_eq!(sent, expected, "reduced motion {enabled}");
        }
    }

    #[test]
    fn heat_without_fuel_or_burn_hold_does_not_emit_visual_fire() {
        // Sparks follow fire events (fuel / burn-hold), not bare heat ghosts (e.g. empty water).
        let mut app = fire_visual_test_app();
        insert_operational_view_manager(app.world_mut());
        let cell = UVec2::new(4, 4);
        let n = (cell.x * cell.y) as usize;
        app.world_mut().spawn((
            Chunk {
                coord: IVec2::ZERO,
            },
            ChunkCellMatrix::new(cell),
            ChunkSurfaceFire {
                heat: 0.9,
                fuel: 0.0,
            },
            ChunkFireOverlay {
                heat: vec![0.9; n],
                fuel: vec![0.0; n],
                smoke: vec![0.0; n],
                toxic: vec![0.0; n],
                burn_hold: vec![0; n],
            },
            sample_emitter(),
        ));
        sync_representation_policy(app.world_mut());
        app.update();
        let by_view = app.world().resource::<FireVisualFramesByView>();
        let frame = tactical_fire_visual(by_view);
        assert!(
            frame.instances.is_empty(),
            "ghost heat with no fuel/burn-hold must not invent fire visuals"
        );
    }

    #[test]
    fn fueled_heat_on_cells_emits_visual_fire_even_if_chunk_is_coastal() {
        // Ship/building fuel on a water-adjacent chunk still burns — no geographic ban.
        let mut app = fire_visual_test_app();
        insert_operational_view_manager(app.world_mut());
        let cell = UVec2::new(4, 4);
        let n = (cell.x * cell.y) as usize;
        let mut fuel = vec![0.0; n];
        fuel[0] = 0.8;
        let mut heat = vec![0.0; n];
        heat[0] = 0.85;
        app.world_mut().spawn((
            Chunk {
                coord: IVec2::ZERO,
            },
            ChunkCellMatrix::new(cell),
            ChunkSurfaceFire {
                heat: 0.85,
                fuel: 0.8,
            },
            ChunkFireOverlay {
                heat,
                fuel,
                smoke: vec![0.0; n],
                toxic: vec![0.0; n],
                burn_hold: vec![0; n],
            },
            sample_emitter(),
        ));
        sync_representation_policy(app.world_mut());
        app.update();
        let by_view = app.world().resource::<FireVisualFramesByView>();
        let frame = tactical_fire_visual(by_view);
        assert!(
            !frame.instances.is_empty(),
            "fueled fire event must produce visual instances"
        );
    }

    /// 4x4 chunk, cells 0 and 1 hot and fueled; `codes` are the stand render codes for cells 0 and 1.
    fn spawn_stand_gated_chunk(app: &mut App, codes: [u8; 2]) {
        use crate::systems::ecology::ChunkCellStand;
        let cell = UVec2::new(4, 4);
        let n = (cell.x * cell.y) as usize;
        let mut heat = vec![0.0; n];
        let mut fuel = vec![0.0; n];
        for i in 0..2 {
            heat[i] = 0.85;
            fuel[i] = 0.8;
        }
        let mut stand = ChunkCellStand::new(n);
        stand.seeded = true;
        let mut render = vec![crate::systems::ecology::CELL_GRASS; n];
        render[0] = codes[0];
        render[1] = codes[1];
        stand.render = render.into();
        app.world_mut().spawn((
            Chunk { coord: IVec2::ZERO },
            ChunkCellMatrix::new(cell),
            ChunkSurfaceFire { heat: 0.85, fuel: 0.8 },
            ChunkFireOverlay {
                heat,
                fuel,
                smoke: vec![0.0; n],
                toxic: vec![0.0; n],
                burn_hold: vec![0; n],
            },
            stand,
            sample_emitter(),
        ));
    }

    #[test]
    fn burnt_cell_emits_no_fire_row_and_burning_cell_does() {
        use crate::systems::ecology::{CELL_BURNING, CELL_BURNT};
        let mut app = fire_visual_test_app();
        insert_operational_view_manager(app.world_mut());
        spawn_stand_gated_chunk(&mut app, [CELL_BURNING, CELL_BURNT]);
        sync_representation_policy(app.world_mut());
        app.update();
        let by_view = app.world().resource::<FireVisualFramesByView>();
        let frame = tactical_fire_visual(by_view);
        // Same input: the tree draw says exactly one cell burns, the fire rows say the same.
        assert_eq!(
            frame.instances.len(),
            1,
            "one CELL_BURNING cell -> one row; the CELL_BURNT cell (still hot) must emit none"
        );
    }

    #[test]
    fn all_cells_burnt_out_emits_no_fire_rows_even_with_chunk_surface_heat() {
        use crate::systems::ecology::CELL_BURNT;
        let mut app = fire_visual_test_app();
        insert_operational_view_manager(app.world_mut());
        spawn_stand_gated_chunk(&mut app, [CELL_BURNT, CELL_BURNT]);
        sync_representation_policy(app.world_mut());
        app.update();
        let by_view = app.world().resource::<FireVisualFramesByView>();
        let frame = tactical_fire_visual(by_view);
        assert!(
            frame.instances.is_empty(),
            "no burning cell: no flame at the chunk centre from lingering scalar surface fire"
        );
    }

    #[test]
    fn cell_flame_stage_follows_stand_code_else_overlay() {
        use super::{cell_flame_stage, BurnStage};
        use crate::systems::ecology::{CELL_BURNING, CELL_BURNT};
        let codes = [CELL_BURNING, CELL_BURNT];
        assert_eq!(cell_flame_stage(Some(&codes), 0, 0.8, 0.5, 0), BurnStage::Flaming);
        assert_eq!(cell_flame_stage(Some(&codes), 1, 0.8, 0.5, 0), BurnStage::Out);
        assert_eq!(cell_flame_stage(Some(&codes), 9, 0.8, 0.5, 0), BurnStage::Out);
        assert_eq!(cell_flame_stage(None, 1, 0.8, 0.5, 0), BurnStage::Flaming);
    }

    #[test]
    fn fire_visual_instances_span_multiple_chunks_in_world_space() {
        let mut app = fire_visual_test_app();

        let cell = UVec2::new(16, 16);
        for coord in [
            IVec2::new(0, 0),
            IVec2::new(4, 0),
            IVec2::new(-3, 2),
        ] {
            app.world_mut().spawn((
                Chunk { coord },
                ChunkCellMatrix::new(cell),
                ChunkSurfaceFire {
                    heat: 0.55,
                    fuel: 1.0,
                },
                sample_emitter(),
            ));
        }

        sync_representation_policy(app.world_mut());
        app.update();

        let by_view = app.world().resource::<FireVisualFramesByView>();
        let frame = tactical_fire_visual(by_view);
        assert_eq!(
            frame.instances.len(),
            3,
            "expected one GPU row per burning chunk"
        );

        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut chunk_keys = std::collections::HashSet::new();
        for row in &frame.instances {
            let gx = row.chunk_xy_heat_lum.x;
            let gy = row.chunk_xy_heat_lum.y;
            chunk_keys.insert((gx as i32, gy as i32));
            let w = row.world_xyz_radius;
            min_x = min_x.min(w.x);
            max_x = max_x.max(w.x);
            min_y = min_y.min(w.y);
            max_y = max_y.max(w.y);
        }
        assert_eq!(chunk_keys.len(), 3, "chunk indices must not collapse");

        let span_x = max_x - min_x;
        let span_y = max_y - min_y;
        let chunk_w = cell.x as f32;
        assert!(
            span_x > chunk_w * 1.5 || span_y > chunk_w * 1.5,
            "world sample positions should span more than one chunk width (span_x={span_x}, span_y={span_y}, chunk_w={chunk_w})"
        );
    }

    #[test]
    fn strategic_band_keeps_full_frame_but_projection_drops_gpu_instances() {
        let mut app = fire_visual_test_app();

        {
            let mut w = app.world_mut().resource_mut::<WorldRepresentationFrame>();
            w.bands.global = WorldLodBand::Strategic;
        }
        sync_representation_policy(app.world_mut());

        let cell = UVec2::new(8, 8);
        app.world_mut().spawn((
            Chunk { coord: IVec2::new(1, 0) },
            ChunkCellMatrix::new(cell),
            ChunkSurfaceFire {
                heat: 0.6,
                fuel: 1.0,
            },
            sample_emitter(),
        ));

        app.update();

        let by_view = app.world().resource::<FireVisualFramesByView>();
        let frame = tactical_fire_visual(by_view);
        assert_eq!(frame.instances.len(), 1);
        assert_eq!(frame.chunk_heat.len(), 1);
        assert_eq!(frame.chunk_heat[0].chunk, IVec2::new(1, 0));

        let graph = app.world().resource::<RenderProjectionGraph>();
        let gpu = &graph.fire;
        assert_eq!(gpu.instance_buffer.len(), 1);
        assert_eq!(gpu.chunk_heat.len(), 1);
    }

    #[test]
    fn operational_band_caps_projected_instances_full_frame_untouched() {
        let mut app = fire_visual_test_app();

        {
            let engine = WorldLodPolicyEngine::default();
            let mut w = app.world_mut().resource_mut::<WorldRepresentationFrame>();
            *w = engine.evaluate(
                LodInputs {
                    zoom_level: 0.5,
                    ..Default::default()
                },
                &[],
            );
            assert_eq!(w.global_band(), WorldLodBand::Operational);
        }
        sync_representation_policy(app.world_mut());
        insert_operational_view_manager(app.world_mut());

        let cell = UVec2::new(4, 4);
        let n = CLUSTERED_FIRE_INSTANCE_CAP + 7;
        for i in 0..n {
            // Keep all burning chunks within fire-streaming wake radius of default focus (0,0).
            let coord = IVec2::new(i as i32 % 13 - 6, i as i32 / 13 - 6);
            app.world_mut().spawn((
                Chunk { coord },
                ChunkCellMatrix::new(cell),
                ChunkSurfaceFire {
                    heat: 0.95,
                    fuel: 1.0,
                },
                sample_emitter(),
            ));
        }

        sync_representation_policy(app.world_mut());
        app.update();

        let by_view = app.world().resource::<FireVisualFramesByView>();
        let frame = tactical_fire_visual(by_view);
        assert_eq!(frame.chunk_heat.len(), n);
        assert_eq!(frame.instances.len(), n);

        let graph = app.world().resource::<RenderProjectionGraph>();
        let gpu = &graph.fire;
        assert_eq!(gpu.instance_buffer.len(), CLUSTERED_FIRE_INSTANCE_CAP);
        assert!(gpu.chunk_heat.len() < n, "chunk heat should be binned for GPU projection");
    }

    #[test]
    fn committed_fence_matches_fire_stamp_before_projection() {
        let mut app = fire_visual_test_app();

        let cell = UVec2::new(8, 8);
        app.world_mut().spawn((
            Chunk { coord: IVec2::ZERO },
            ChunkCellMatrix::new(cell),
            ChunkSurfaceFire {
                heat: 0.6,
                fuel: 1.0,
            },
            sample_emitter(),
        ));

        sync_representation_policy(app.world_mut());
        app.update();

        let by_view = app.world().resource::<FireVisualFramesByView>();
        let frame = tactical_fire_visual(by_view);
        let fence = app
            .world()
            .resource::<crate::render::CommittedVisualSnapshotFence>();
        assert_eq!(fence.fire, frame.stamp);
        let graph = app.world().resource::<RenderProjectionGraph>();
        assert!(!graph.fire.instance_buffer.is_empty());
    }
}