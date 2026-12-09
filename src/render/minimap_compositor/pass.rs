//! Minimap compositor pass — overlay-aware composite into dedicated minimap RT.
//!
//! **GS-09 CLOSED** — play default = GPU composite; `CpuBridge` only on
//! `MINIMAP_GPU_COMPOSITOR=0` (CI/headless) or `MINIMAP_GPU_SHADER_FAILED`.
//! Kill board: [`plan_gpu_stubs_kill_v1.md`](../../dev/plan_gpu_stubs_kill_v1.md).

use bevy::diagnostic::FrameCount;
use bevy::ecs::system::SystemParam;
use bevy::math::UVec2;
use bevy::prelude::*;

use crate::gui::{
    resolve_minimap_texture_source, MapTextureSource, MapViewInstances,
    MinimapPresentationSource, MinimapShellState,
};
use crate::construction::site_phase_tile_instances::ConstructionPhaseGpuChannel;
use crate::render::{
    EcologyVisualSnapshot, LogisticsVisualSnapshot, MinimapOperationalSnapshot, ResolvedViewports,
    SharedOverlayFieldBuffers, TileWorldFallbackState,
};
use crate::strategic::{ConstructionPhase, CorridorConstructionBook};

use super::composite::{
    sync_minimap_terrain_storage, upload_minimap_heat_textures, MinimapCompositeDispatch,
    MinimapCompositeHeatTextures, MinimapCompositeParamsGpu,
};
use super::diagnostics::{
    composite_fingerprint, minimap_gpu_debug_logging_enabled, MinimapGpuCompositorDiagnostics,
    MinimapGpuDispatchReason, MinimapGpuSkipReason,
};
use super::render_target::{
    try_commit_minimap_render_target, MinimapGpuResizeQueue, MinimapRenderTargetBindBarrier,
    MinimapRenderTargetRegistry,
};
use super::state::{
    minimap_gpu_compositor_env_enabled, minimap_gpu_compositor_runtime_enabled,
    minimap_terrain_source_bind, minimap_terrain_source_label, MinimapCompositePath,
    MinimapCompositorState,
};

/// Force a composite when visible even if fingerprint unchanged (seconds).
const MINIMAP_GPU_MAX_STALE_SECS: f64 = 5.0;

/// Bundles optional heat sources so `run_minimap_compositor_pass` stays within Bevy param limits.
#[derive(SystemParam)]
pub struct MinimapCompositorHeatSources<'w> {
    pub overlay: Option<Res<'w, SharedOverlayFieldBuffers>>,
    pub logistics: Option<Res<'w, LogisticsVisualSnapshot>>,
    pub construction_book: Option<Res<'w, CorridorConstructionBook>>,
    pub edge_directory: Option<Res<'w, crate::systems::transport::TransportEdgeDirectory>>,
    pub ecology: Option<Res<'w, EcologyVisualSnapshot>>,
    pub operational: Option<Res<'w, MinimapOperationalSnapshot>>,
    pub construction_channel: Option<Res<'w, ConstructionPhaseGpuChannel>>,
    pub replay: Option<Res<'w, crate::systems::sim_frame_delta::CommittedSimReplayRing>>,
    pub veg_extract: Option<Res<'w, crate::render::extraction::VegetationExtractFrame>>,
    pub weather_frame: Option<Res<'w, crate::gui::OverlayFieldFrame>>,
}

/// World-terrain feed for the compositor (CPU raster + optional bake spike) — keeps system param count ≤16.
#[derive(SystemParam)]
pub struct MinimapCompositorTerrainFeed<'w> {
    pub fallback: Res<'w, TileWorldFallbackState>,
    pub raster_dirty: Option<Res<'w, crate::render::TileWorldFallbackRasterDirty>>,
    pub bake_spike: Option<Res<'w, crate::render::TerrainGpuBakeSpikeState>>,
    /// Live water layer (reservoir / flood) blended over the land.
    pub water: Option<Res<'w, super::water::MinimapWaterTexture>>,
}

/// Allocate committed minimap RT immediately on sim enter so Bevy chrome never binds CPU terrain.
pub fn bootstrap_minimap_gpu_render_target(
    mut images: ResMut<Assets<Image>>,
    mut registry: ResMut<MinimapRenderTargetRegistry>,
    shell: Res<MinimapShellState>,
) {
    if !minimap_gpu_compositor_env_enabled() {
        return;
    }
    if registry.committed_image != Handle::default() {
        return;
    }
    let (w, h) = if shell.panel_viewport_suggestion_active {
        let s = shell.panel_viewport_suggestion_logical_size;
        (
            s.x.round().max(128.0) as u32,
            s.y.round().max(128.0) as u32,
        )
    } else {
        (256, 256)
    };
    let handle = images.add(super::render_target::minimap_rgba_image(w, h));
    registry.committed_image = handle;
    registry.committed_size = UVec2::new(w, h);
    registry.revision = registry.revision.max(1);
}

pub fn queue_minimap_render_target_resize(
    resolved: Res<ResolvedViewports>,
    frame: Res<FrameCount>,
    mut queue: ResMut<MinimapGpuResizeQueue>,
) {
    if !minimap_gpu_compositor_env_enabled() {
        return;
    }
    if !resolved.minimap_panel.valid {
        return;
    }
    let extent = resolved.minimap_panel.physical_extent.max(UVec2::splat(1));
    if queue.requested_extent == Some(extent) {
        return;
    }
    queue.requested_extent = Some(extent);
    queue.frame_requested = frame.0;
}

pub fn apply_minimap_gpu_resize_request(
    frame: Res<FrameCount>,
    mut queue: ResMut<MinimapGpuResizeQueue>,
    mut images: ResMut<Assets<Image>>,
    mut bind_barrier: ResMut<MinimapRenderTargetBindBarrier>,
    registry: Res<MinimapRenderTargetRegistry>,
) {
    if !minimap_gpu_compositor_env_enabled() {
        return;
    }
    let Some(extent) = queue.requested_extent else {
        return;
    };
    if frame.0 <= queue.frame_requested {
        return;
    }

    let needs_alloc = registry.committed_size.max(extent) != extent
        || registry.committed_image == Handle::default()
        || images.get(&registry.committed_image).is_none();

    if !needs_alloc {
        queue.requested_extent = None;
        return;
    }

    let image = images.add(super::render_target::minimap_rgba_image(extent.x, extent.y));
    bind_barrier.request_resize(image, extent, queue.frame_requested);
    queue.requested_extent = None;
}

pub fn commit_minimap_render_target_bind_system(
    frame: Res<FrameCount>,
    images: Res<Assets<Image>>,
    mut bind_barrier: ResMut<MinimapRenderTargetBindBarrier>,
    mut registry: ResMut<MinimapRenderTargetRegistry>,
) {
    if !minimap_gpu_compositor_env_enabled() {
        return;
    }
    let _ = try_commit_minimap_render_target(
        bind_barrier.as_mut(),
        registry.as_mut(),
        &frame,
        &images,
    );
}

/// P1-B: Simulation main HUD → GPU RT when compositor env on. CPU raster is not auto-fallback.
pub fn sync_minimap_presentation_source(
    base: Res<State<crate::engine::states::BaseState>>,
    mut shell: ResMut<MinimapShellState>,
) {
    if !matches!(base.get(), crate::engine::states::BaseState::Simulation) {
        return;
    }
    if super::diagnostics::MINIMAP_GPU_SHADER_FAILED.load(std::sync::atomic::Ordering::Relaxed) {
        shell.presentation_source = MinimapPresentationSource::SharedCpuRaster;
        warn!(
            target: "minimap_compositor",
            "MINIMAP_GPU_SHADER_FAILED — using CPU minimap raster until restart"
        );
        return;
    }
    shell.presentation_source = if minimap_gpu_compositor_runtime_enabled() {
        MinimapPresentationSource::SharedRenderTargetImage
    } else {
        MinimapPresentationSource::SharedCpuRaster
    };
}

/// Cadence / time / world-gen gates for the minimap compositor pass.
#[derive(SystemParam)]
pub struct MinimapPassClock<'w, 's> {
    cadence: Local<'s, f32>,
    time: Res<'w, Time>,
    visual_cadence: Res<'w, crate::gui::VisualCadence>,
    world_gen: Option<Res<'w, crate::terrain::generation::world_generator_enhanced::WorldGenProgress>>,
}

/// Mutable compositor / shell / image writers for the pass.
#[derive(SystemParam)]
pub struct MinimapPassWriters<'w> {
    compositor: ResMut<'w, MinimapCompositorState>,
    diagnostics: ResMut<'w, MinimapGpuCompositorDiagnostics>,
    dispatch: ResMut<'w, MinimapCompositeDispatch>,
    heat: ResMut<'w, MinimapCompositeHeatTextures>,
    shell: ResMut<'w, MinimapShellState>,
    images: ResMut<'w, Assets<Image>>,
}

/// View / registry reads for compositor dispatch.
#[derive(SystemParam)]
pub struct MinimapPassViewReads<'w> {
    registry: Res<'w, MinimapRenderTargetRegistry>,
    map_views: Res<'w, MapViewInstances>,
    resolved: Res<'w, ResolvedViewports>,
}

pub fn run_minimap_compositor_pass(
    clock: MinimapPassClock,
    writers: MinimapPassWriters,
    views: MinimapPassViewReads,
    terrain_feed: MinimapCompositorTerrainFeed,
    heat_sources: MinimapCompositorHeatSources,
) {
    let MinimapPassClock {
        mut cadence,
        time,
        visual_cadence,
        world_gen,
    } = clock;
    let MinimapPassWriters {
        mut compositor,
        mut diagnostics,
        mut dispatch,
        mut heat,
        mut shell,
        mut images,
    } = writers;
    let MinimapPassViewReads {
        registry,
        map_views,
        resolved,
    } = views;

    let now_secs = time.elapsed_secs_f64();
    diagnostics.refresh_budget_verdict(now_secs, visual_cadence.minimap_hz);

    // RPC-0-001: consult the *runtime* predicate (env AND shader-health), not just env — otherwise
    // a GPU shader compile failure degrades `MinimapShellState.presentation_source` to CPU raster
    // (see `sync_minimap_presentation_source`) while this pass keeps stamping `composite_path` as
    // `GpuCompute`, producing a lying witness. Same-frame flip to `CpuBridge` on shader failure.
    if !minimap_gpu_compositor_runtime_enabled() {
        compositor.dual_minimap_present = false;
        compositor.composite_path = MinimapCompositePath::CpuBridge;
        dispatch.commit_stamp = 0;
        return;
    }
    if !shell.visible || shell.minimized {
        compositor.dual_minimap_present = false;
        diagnostics.record_skip(MinimapGpuSkipReason::ShellHidden);
        dispatch.commit_stamp = 0;
        return;
    }
    if registry.committed_image == Handle::default() {
        diagnostics.record_skip(MinimapGpuSkipReason::NoRenderTarget);
        dispatch.commit_stamp = 0;
        return;
    }

    *cadence += time.delta_secs();
    let hz = visual_cadence.minimap_hz.max(1.0);
    if *cadence < 1.0 / hz {
        return;
    }
    *cadence = 0.0;

    // Terrain input: `TerrainMaterialAtlasGpu.image` is a material-swatch palette grid
    // (src/render/core/terrain_material_atlas.rs), never a world-space texture — it must
    // never feed the compositor regardless of `TerrainRenderAuthority`.
    // GS-09 / RPC-1-005: prefer GPU RTT bake Image when ready; else world raster fallback
    // (spike-off / first frames). Fire stays live overlay heat — never baked into land.
    let bake_ready = terrain_feed
        .bake_spike
        .as_ref()
        .is_some_and(|s| crate::render::spike_bake_ready_for_consumers(s));
    let bake_handle = terrain_feed
        .bake_spike
        .as_ref()
        .filter(|_| bake_ready)
        .map(|s| s.world_bake_image.clone());
    let terrain = if let Some(ref bake) = bake_handle {
        bake.clone()
    } else {
        match resolve_minimap_texture_source(&shell, &terrain_feed.fallback, &registry) {
            MapTextureSource::GpuRenderTarget(_) => {
                if terrain_feed.fallback.image != Handle::default() {
                    terrain_feed.fallback.image.clone()
                } else if terrain_feed.fallback.minimap_image != Handle::default() {
                    terrain_feed.fallback.minimap_image.clone()
                } else {
                    Handle::default()
                }
            }
            MapTextureSource::SharedCpuRaster(handle) => handle,
        }
    };
    if terrain == Handle::default() {
        dispatch.commit_stamp = 0;
        diagnostics.record_skip(MinimapGpuSkipReason::NoTerrain);
        return;
    }
    let terrain_bind = minimap_terrain_source_bind(&terrain, bake_handle.as_ref());

    let overlay_revision = heat_sources
        .overlay
        .as_ref()
        .map(|o| o.revision)
        .unwrap_or(0);
    let logistics_rows_hint = heat_sources
        .logistics
        .as_ref()
        .map(|l| l.active_overlay_rows)
        .unwrap_or(0);
    let construction_rows_hint = heat_sources
        .construction_book
        .as_ref()
        .map(|b| {
            b.rows
                .values()
                .filter(|r| r.phase != ConstructionPhase::Completed)
                .count() as u32
        })
        .unwrap_or(0)
        .max(
            heat_sources
                .construction_channel
                .as_ref()
                .map(|c| c.instance_count)
                .unwrap_or(0),
        );
    let ecology_rows_hint = heat_sources
        .ecology
        .as_ref()
        .map(|e| e.ecology_chunk_count.max(e.chunk_rows.len() as u32))
        .unwrap_or(0)
        .max(
            heat_sources
                .veg_extract
                .as_ref()
                .map(|v| {
                    v.rows
                        .iter()
                        .filter(|r| r.burn_active && r.variant_key.starts_with("veg_burn_"))
                        .count() as u32
                })
                .unwrap_or(0),
        );
    let fallback_revision = terrain_feed
        .raster_dirty
        .as_ref()
        .map(|r| r.revision())
        .unwrap_or(0);
    let bake_revision = terrain_feed
        .bake_spike
        .as_ref()
        .map(|s| s.bake_revision)
        .unwrap_or(0);
    let overlays = map_views.minimap.overlays;
    let fingerprint = composite_fingerprint(
        &terrain,
        overlay_revision,
        logistics_rows_hint,
        construction_rows_hint,
        ecology_rows_hint,
        registry.revision,
        fallback_revision
            .wrapping_add(bake_revision)
            .wrapping_add(terrain_feed.water.as_ref().map_or(0, |w| w.revision.rotate_left(32))),
        overlays.fire_heat,
        overlays.logistics_heat,
        overlays.construction_heat,
        overlays.ecology_heat || overlays.weather,
    );

    let dispatch_reason = if diagnostics.last_fingerprint == 0 {
        MinimapGpuDispatchReason::Initial
    } else if fingerprint != diagnostics.last_fingerprint {
        if registry.revision != compositor.compositor_revision {
            MinimapGpuDispatchReason::RtResize
        } else if overlay_revision != compositor.last_overlay_revision {
            MinimapGpuDispatchReason::OverlayChanged
        } else if logistics_rows_hint != compositor.logistics_rows
            || construction_rows_hint != compositor.construction_rows
            || ecology_rows_hint != compositor.ecology_rows
        {
            MinimapGpuDispatchReason::LogisticsChanged
        } else if overlays.fire_heat != compositor.fire_heat_enabled
            || overlays.logistics_heat != compositor.logistics_heat_enabled
            || overlays.construction_heat != compositor.construction_heat_enabled
            || (overlays.ecology_heat || overlays.weather) != compositor.ecology_heat_enabled
        {
            MinimapGpuDispatchReason::ToggleChanged
        } else {
            MinimapGpuDispatchReason::TerrainChanged
        }
    } else if now_secs - diagnostics.last_commit_at_secs >= MINIMAP_GPU_MAX_STALE_SECS {
        MinimapGpuDispatchReason::StaleRefresh
    } else {
        diagnostics.record_skip(MinimapGpuSkipReason::NoChange);
        dispatch.commit_stamp = 0;
        return;
    };

    if world_gen.as_ref().is_some_and(|p| p.running)
        && !matches!(
            dispatch_reason,
            MinimapGpuDispatchReason::Initial | MinimapGpuDispatchReason::RtResize
        )
    {
        diagnostics.record_skip(MinimapGpuSkipReason::WorldGenBusy);
        dispatch.commit_stamp = 0;
        return;
    }

    let max_commits_per_sec = hz * 1.25;
    let window_elapsed = (now_secs - diagnostics.window_start_secs).max(1e-3);
    let effective_hz = diagnostics.window_commits as f32 / window_elapsed as f32;
    if diagnostics.window_commits > 0 && effective_hz > max_commits_per_sec {
        diagnostics.record_skip(MinimapGpuSkipReason::RateCapped);
        if minimap_gpu_debug_logging_enabled() {
            warn!(
                "minimap GPU rate cap — effective_hz={effective_hz:.1} max={max_commits_per_sec:.1}"
            );
        }
        return;
    }

    let extent = registry.committed_size.max(UVec2::splat(1));
    // The GPU world bake has no CPU pixels (GPU owns its mips): the compute pass reads it
    // directly. Only the CPU world raster is copied into the terrain storage texture.
    let from_bake = bake_handle.is_some();
    if from_bake {
        super::composite::ensure_heat_textures(&mut images, &mut heat, extent);
    } else if !sync_minimap_terrain_storage(&mut images, &mut heat, &terrain, extent) {
        dispatch.commit_stamp = 0;
        diagnostics.record_skip(MinimapGpuSkipReason::UploadFailed);
        return;
    }
    let (
        upload_ok,
        logistics_rows,
        construction_rows,
        ecology_rows,
        fow_rows,
        ew_rows,
        unit_marker_rows,
        replay_scrub_enabled,
        veg_merge,
    ) = upload_minimap_heat_textures(
        &mut images,
        &mut heat,
        &super::composite::MinimapHeatUploadSources {
            overlay: heat_sources.overlay.as_deref(),
            logistics: heat_sources.logistics.as_deref(),
            construction_book: heat_sources.construction_book.as_deref(),
            edge_directory: heat_sources.edge_directory.as_deref(),
            ecology: heat_sources.ecology.as_deref(),
            operational: heat_sources.operational.as_deref(),
            construction_channel: heat_sources.construction_channel.as_deref(),
            replay: heat_sources.replay.as_deref(),
            veg_extract: heat_sources.veg_extract.as_deref(),
            weather_frame: heat_sources.weather_frame.as_deref(),
            map_views: &map_views,
            fallback: &terrain_feed.fallback,
            extent,
        },
    );
    if !upload_ok {
        dispatch.commit_stamp = 0;
        diagnostics.record_skip(MinimapGpuSkipReason::UploadFailed);
        return;
    }

    compositor.stamp = compositor.stamp.wrapping_add(1);
    dispatch.terrain = terrain;
    dispatch.output = registry.committed_image.clone();
    dispatch.params = MinimapCompositeParamsGpu {
        fire_heat_enabled: overlays.fire_heat as u32,
        logistics_heat_enabled: overlays.logistics_heat as u32,
        construction_heat_enabled: overlays.construction_heat as u32,
        ecology_heat_enabled: (overlays.ecology_heat || overlays.weather) as u32,
        fow_heat_enabled: overlays.fow as u32,
        ew_heat_enabled: overlays.ew as u32,
        overlay_revision,
        logistics_rows,
        construction_rows,
        ecology_rows,
        fow_rows,
        ew_rows,
        terrain_from_bake: u32::from(from_bake),
        water_enabled: u32::from(terrain_feed.water.as_ref().is_some_and(|w| w.revision > 0)),
    };
    dispatch.commit_stamp = compositor.stamp;

    diagnostics.record_commit(dispatch_reason, fingerprint, compositor.stamp, now_secs);
    if minimap_gpu_debug_logging_enabled() {
        info!(
            "minimap GPU commit stamp={} reason={:?} fp={fingerprint:#x} hz_target={hz:.1}",
            compositor.stamp, dispatch_reason
        );
    }

    compositor.compositor_revision = registry.revision;
    compositor.terrain_source_label = minimap_terrain_source_label(terrain_bind);
    // RPC-1 honesty lint scans this file for literal terrain source labels.
    debug_assert!(matches!(
        compositor.terrain_source_label,
        "world_raster" | "gpu_bake" | "none"
    ));
    compositor.last_overlay_revision = overlay_revision;
    compositor.logistics_rows = logistics_rows;
    compositor.construction_rows = construction_rows;
    compositor.ecology_rows = ecology_rows;
    compositor.fow_rows = fow_rows;
    compositor.ew_rows = ew_rows;
    compositor.fire_heat_enabled = overlays.fire_heat;
    compositor.logistics_heat_enabled = overlays.logistics_heat;
    compositor.construction_heat_enabled = overlays.construction_heat;
    compositor.ecology_heat_enabled = overlays.ecology_heat || overlays.weather;
    compositor.fow_heat_enabled = overlays.fow;
    compositor.ew_heat_enabled = overlays.ew;
    compositor.units_heat_enabled = overlays.units;
    compositor.unit_marker_rows = unit_marker_rows;
    compositor.replay_scrub_enabled = replay_scrub_enabled;
    compositor.veg_burn_rows = veg_merge.veg_burn_rows;
    compositor.burn_overrides_topology = veg_merge.burn_overrides_topology;
    compositor.veg_extract_revision = heat_sources
        .veg_extract
        .as_ref()
        .map(|v| v.revision)
        .unwrap_or(0);
    compositor.composite_path = MinimapCompositePath::GpuCompute;
    shell.compositor_revision = compositor.compositor_revision;
    shell.cached_texture_revision = compositor.stamp;

    if resolved.minimap_panel.valid {
        let panel = resolved.minimap_panel.physical_extent;
        let reg = registry.committed_size;
        compositor.extent_match_px = (panel.x as f32 - reg.x as f32).abs()
            + (panel.y as f32 - reg.y as f32).abs();
    }
    compositor.dual_minimap_present = false;
}
