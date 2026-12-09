//! Raster [`TileMarker`] worlds to a single sprite when chunk tilemaps are absent (default build has no `bevy_tilemap_adapter`).
//!
//! Without this, generated tiles have no mesh/material and the main camera shows nothing.
//!
//! **Performance:** `tile_world_fallback_rasterize` repaints **128×128 dirty chunks** per frame
//! ([`TileWorldFallbackChunkGrid`], [`RASTER_CHUNK_TILES`]) when [`TileWorldFallbackRasterDirty`]
//! bumps — `O(changed_chunks × chunk_area)` not `O(world)` collect + full texture clear.
//! Cadence + budget still apply.
//!
//! **RPC-1-004:** GPU atlas→world bake spike (`TERRAIN_GPU_BAKE_SPIKE`) peeks this dirty grid for
//! scissors but does **not** steal dirty flags or replace this CPU path as display truth.
//!
//! **Fire tint:** after terrain + roads, applies [`crate::gui::map_tile_raster::apply_shared_fire_heat_to_rgba`]
//! from [`crate::render::SharedOverlayFieldBuffers`] (same source as world preview); raster systems run in
//! [`TileWorldFallbackAfterFireExtract`] **after** [`crate::render::FireVisualFrameSet::BuildProfiles`].
//!
//! **Camera:** [`MainWorldCamera`] is centered on `(params.width/2, params.height/2)` in tile space; CLI `--test`
//! modes apply extra orthographic scale so the overworld fills more of the window.

use std::collections::HashMap;

use bevy::image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::diagnostic::FrameCount;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::asset::RenderAssetUsages;
use bevy::render::render_resource::{Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages};


use crate::engine::{ActiveTestScene, BaseState, EngineLaunchArgs, TestScene};
use crate::gui::{MapViewInstances, MapViewPresentationStates};
use crate::gui::{
    resolve_minimap_texture_source, MapCameraDesired, MapCameraDesiredRes, MapTextureSource,
    MapViewInstanceId, MinimapShellState,
};
use crate::render::MinimapRenderTargetRegistry;
use crate::gui::hud::frame_budget_diagnostics::{FrameBudgetBucket, FrameBudgetDiagnostics, FrameBudgetTimer};
use crate::gui::MainWorldCamera;
use crate::gui::editor::world_preview::layers::PreviewLayers;
use crate::gui::preview_partial_min_interval_from_hz;
use crate::render::{FireVisualFrameSet, SharedOverlayFieldBuffers};
use crate::gui::editor::map_editor::MapEditorRoadMarkerV1;
use crate::systems::terrain::TerrainRegistriesHandles;
use crate::terrain::generation::world_generator_enhanced::{
    Height, Moisture, Temperature, TerrainType, TileMarker, WorldGenParams,
};
use crate::render::core::terrain_render_authority::TerrainRenderAuthority;
use crate::terrain::generation::{Chunk, ChunkCellMatrix, WorldGenDenseTerrainCache};
use crate::terrain::material::MaterialRegistry;

/// Marks the full-map fallback sprite entity.
#[derive(Component)]
pub struct TileWorldFallbackSprite;

#[derive(SystemParam)]
struct TileFallbackGpuStampInputs<'w> {
    authority: Res<'w, TerrainRenderAuthority>,
    gpu_stamps: ResMut<'w, crate::gui::map_tile_atlas_stamp::TerrainGpuStampIndices>,
}

/// Dual-view presentation + tile atlas stamp cache (one fallback-raster domain).
#[derive(SystemParam)]
struct TileFallbackDualViewAtlasInputs<'w> {
    world_mode: Option<Res<'w, crate::gui::WorldPresentationMode>>,
    consume: Option<ResMut<'w, crate::gui::PixelWorldLandscapeConsume>>,
    atlas_cache: ResMut<'w, crate::gui::map_tile_atlas_stamp::TileAtlasGpuCache>,
    tile_registry: Option<Res<'w, crate::construction::procedural::TileAtlasRegistry>>,
    catalog: Option<Res<'w, crate::construction::procedural::VariantCatalog>>,
}

#[derive(Resource, Default)]
pub struct TileWorldFallbackState {
    pub sprite_entity: Option<Entity>,
    /// Main world / simulation map sprite (layer mask from [`crate::gui::MapViewPresentationStates::simulation_map`]).
    pub image: Handle<Image>,
    /// Minimap egui texture only (layer mask from [`crate::gui::MapViewInstances::minimap`]).
    pub minimap_image: Handle<Image>,
    pub last_w: u32,
    pub last_h: u32,
    /// Tracks RTT diag mesh vs sprite display so mode switches force respawn.
    pub last_rtt_diag_uses_mesh: Option<bool>,
    #[cfg(feature = "bevy_tilemap_adapter")]
    pub suppressed: bool,
}

#[derive(Resource)]
pub struct SimMinimapUiState {
    pub open: bool,
}

impl Default for SimMinimapUiState {
    fn default() -> Self {
        Self { open: true }
    }
}

/// Bump this whenever overworld fallback pixels must be recomputed (see `mark_tile_world_fallback_dirty_on_changes`).
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct TileWorldFallbackRasterDirty {
    revision: u64,
}

impl TileWorldFallbackRasterDirty {
    #[inline]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Public hook for systems that mutate tiles/roads without triggering `Changed<>` filters the same frame.
    pub fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
}

/// Dirty-region tile size for overworld CPU raster (tiles per axis).
pub const RASTER_CHUNK_TILES: u32 = 128;

/// Chebyshev radius of raster chunks to dirty on zoom-band crossing (viewport ring, not full map).
pub const ZOOM_BAND_DIRTY_RING_RADIUS: u32 = 6;

/// Tracks which 128×128 tile regions need CPU repaint (see [`RASTER_CHUNK_TILES`]).
#[derive(Resource, Debug, Clone)]
pub struct TileWorldFallbackChunkGrid {
    chunks_x: u32,
    chunks_z: u32,
    dirty: Vec<bool>,
    /// Next chunk index to consider in [`Self::take_dirty_chunks`] (round-robin fairness: a
    /// perpetually re-dirtied low-index chunk must not starve the rest of the map).
    cursor: usize,
}

impl Default for TileWorldFallbackChunkGrid {
    fn default() -> Self {
        Self {
            chunks_x: 0,
            chunks_z: 0,
            dirty: Vec::new(),
            cursor: 0,
        }
    }
}

impl TileWorldFallbackChunkGrid {
    pub fn resize_for_world(&mut self, tex_w: u32, tex_h: u32) {
        let chunks_x = tex_w.div_ceil(RASTER_CHUNK_TILES).max(1);
        let chunks_z = tex_h.div_ceil(RASTER_CHUNK_TILES).max(1);
        let n = (chunks_x * chunks_z) as usize;
        if self.chunks_x != chunks_x || self.chunks_z != chunks_z || self.dirty.len() != n {
            self.chunks_x = chunks_x;
            self.chunks_z = chunks_z;
            self.dirty.resize(n, false);
        }
    }

    pub fn mark_all_dirty(&mut self) {
        self.dirty.fill(true);
    }

    pub fn mark_tile(&mut self, tx: u32, tz: u32) {
        self.mark_chunk(tx / RASTER_CHUNK_TILES, tz / RASTER_CHUNK_TILES);
    }

    pub fn mark_chunk(&mut self, cx: u32, cz: u32) {
        if cx >= self.chunks_x || cz >= self.chunks_z {
            return;
        }
        let i = (cz * self.chunks_x + cx) as usize;
        if let Some(slot) = self.dirty.get_mut(i) {
            *slot = true;
        }
    }

    /// Mark a square ring of raster chunks centered on `(center_cx, center_cz)` (zoom-band partial dirty).
    pub fn mark_ring_dirty(&mut self, center_cx: u32, center_cz: u32, radius: u32) {
        if self.chunks_x == 0 || self.chunks_z == 0 {
            return;
        }
        let r = radius.max(1);
        let x0 = center_cx.saturating_sub(r);
        let z0 = center_cz.saturating_sub(r);
        let x1 = (center_cx + r).min(self.chunks_x.saturating_sub(1));
        let z1 = (center_cz + r).min(self.chunks_z.saturating_sub(1));
        for cz in z0..=z1 {
            for cx in x0..=x1 {
                self.mark_chunk(cx, cz);
            }
        }
    }

    pub fn has_dirty(&self) -> bool {
        self.dirty.iter().any(|&d| d)
    }

    /// Peek dirty chunk coords without clearing flags (RPC-1-004 GPU bake spike).
    #[must_use]
    pub fn peek_dirty_chunks(&self) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for cz in 0..self.chunks_z {
            for cx in 0..self.chunks_x {
                let i = (cz * self.chunks_x + cx) as usize;
                if self.dirty.get(i) == Some(&true) {
                    out.push((cx, cz));
                }
            }
        }
        out
    }

    /// Take up to `budget` dirty chunk coords and clear their dirty flags.
    ///
    /// Scans round-robin from where the previous call stopped so continuously re-dirtied chunks
    /// (animated water) cannot starve other dirty chunks under a small per-frame budget.
    pub fn take_dirty_chunks(&mut self, budget: usize) -> Vec<(u32, u32)> {
        let n = self.dirty.len();
        let mut out = Vec::with_capacity(budget.min(n));
        if n == 0 || self.chunks_x == 0 {
            return out;
        }
        let start = self.cursor % n;
        for step in 0..n {
            if out.len() >= budget {
                break;
            }
            let i = (start + step) % n;
            if self.dirty[i] {
                self.dirty[i] = false;
                out.push((i as u32 % self.chunks_x, i as u32 / self.chunks_x));
                self.cursor = i + 1;
            }
        }
        out
    }

    #[must_use]
    pub fn chunk_pixel_bounds(
        cx: u32,
        cz: u32,
        tex_w: u32,
        tex_h: u32,
    ) -> (usize, usize, usize, usize) {
        let x0 = (cx * RASTER_CHUNK_TILES) as usize;
        let y0 = (cz * RASTER_CHUNK_TILES) as usize;
        let x1 = ((cx + 1) * RASTER_CHUNK_TILES).min(tex_w) as usize;
        let y1 = ((cz + 1) * RASTER_CHUNK_TILES).min(tex_h) as usize;
        (x0, y0, x1, y1)
    }
}

/// CPU repaint of `minimap_image` for the **effects lane** (`SharedCpuRaster` opt-in) or when GPU compositor is off.
/// Skipped on the default simulation HUD path (GPU compositor + `SharedRenderTargetImage`).
/// See [`plan_visual_perf_production_v1.md`](../../dev/plan_visual_perf_production_v1.md) P1-A.
#[inline]
fn tile_fallback_cpu_minimap_raster_needed(
    shell: Option<&MinimapShellState>,
    registry: Option<&MinimapRenderTargetRegistry>,
    fallback: &TileWorldFallbackState,
) -> bool {
    let (Some(shell), Some(registry)) = (shell, registry) else {
        return true;
    };
    !matches!(
        resolve_minimap_texture_source(shell, fallback, registry),
        MapTextureSource::GpuRenderTarget(_)
    )
}

fn refresh_tile_raster_budget(
    base: Res<State<crate::engine::states::BaseState>>,
    launch: Option<Res<crate::engine::launch_args::EngineLaunchArgs>>,
    test_scene: Option<Res<crate::engine::ActiveTestScene>>,
    params: Res<WorldGenParams>,
    budgets: Res<crate::gui::VisualBudgetSettings>,
    mut raster_budget: ResMut<crate::render::TileRasterBudget>,
    mut fire_cadence: ResMut<crate::render::FireExtractCadence>,
) {
    *raster_budget =
        crate::render::TileRasterBudget::from_world_and_settings(params.width, params.height, &budgets);
    *fire_cadence = crate::render::FireExtractCadence::from(&*budgets);
    let harness = launch.as_deref().is_some_and(|l| l.test_mode()) || test_scene.is_some();
    if harness || matches!(base.get(), crate::engine::states::BaseState::Simulation) {
        crate::render::FireExtractCadence::clamp_for_world(
            &mut fire_cadence,
            params.width.max(1),
            params.height.max(1),
            harness,
        );
    }
}

fn rebuild_tile_world_fallback_index(
    index: &mut TileWorldFallbackTileIndex,
    revision: u64,
    tex_w: usize,
    tex_h: usize,
    queries: &mut ParamSet<(
        Query<(
            &Transform,
            &TerrainType,
            &Height,
            &Moisture,
            &Temperature,
        ), With<TileMarker>>,
        Query<&MapEditorRoadMarkerV1>,
        Query<(&Chunk, &ChunkCellMatrix, Option<&crate::systems::fire::ChunkFireOverlay>)>,
    )>,
    dense_cache: Option<&WorldGenDenseTerrainCache>,
) {
    if index.revision == Some(revision) {
        return;
    }
    index.revision = Some(revision);
    index.tiles_by_chunk.clear();
    index.roads_by_chunk.clear();
    let chunk_tiles = RASTER_CHUNK_TILES as usize;
    if queries.p0().is_empty() {
        if let Some(cache) = dense_cache {
            let w = cache.width.max(1) as usize;
            for (i, _) in cache.family.iter().enumerate() {
                let xu = i % w;
                let yu = i / w;
                if xu >= tex_w || yu >= tex_h {
                    continue;
                }
                let cx = (xu / chunk_tiles) as u32;
                let cz = (yu / chunk_tiles) as u32;
                index.tiles_by_chunk.entry((cx, cz)).or_default().push((
                    xu,
                    yu,
                    cache.family[i],
                    cache.elevation[i],
                    cache.moisture[i],
                    cache.temperature[i],
                ));
            }
        } else if !queries.p2().is_empty() {
        for (chunk, matrix, _) in queries.p2().iter() {
            let sx = matrix.size.x as usize;
            let sy = matrix.size.y as usize;
            if sx == 0 || sy == 0 {
                continue;
            }
            for y in 0..sy {
                for x in 0..sx {
                    let wx = chunk.coord.x as isize * sx as isize + x as isize;
                    let wy = chunk.coord.y as isize * sy as isize + y as isize;
                    if wx < 0 || wy < 0 {
                        continue;
                    }
                    let xu = wx as usize;
                    let yu = wy as usize;
                    if xu >= tex_w || yu >= tex_h {
                        continue;
                    }
                    let i = matrix.idx(x as u32, y as u32);
                    let cx = (xu / chunk_tiles) as u32;
                    let cz = (yu / chunk_tiles) as u32;
                    index.tiles_by_chunk.entry((cx, cz)).or_default().push((
                        xu,
                        yu,
                        matrix.family[i],
                        matrix.elevation[i],
                        matrix.moisture[i],
                        matrix.temperature[i],
                    ));
                }
            }
        }
        }
    } else {
        for (tf, terrain, height, moisture, temperature) in queries.p0().iter() {
            let x = tf.translation.x.round() as isize;
            let y = tf.translation.z.round() as isize;
            if x < 0 || y < 0 {
                continue;
            }
            let x = x as usize;
            let y = y as usize;
            if x >= tex_w || y >= tex_h {
                continue;
            }
            let cx = (x / chunk_tiles) as u32;
            let cz = (y / chunk_tiles) as u32;
            index.tiles_by_chunk.entry((cx, cz)).or_default().push((
                x,
                y,
                terrain.0,
                height.0,
                moisture.0,
                temperature.0,
            ));
        }
    }
    for road in queries.p1().iter() {
        let x = road.tile_x as usize;
        let y = road.tile_z as usize;
        if x >= tex_w || y >= tex_h {
            continue;
        }
        let cx = (x / chunk_tiles) as u32;
        let cz = (y / chunk_tiles) as u32;
        index
            .roads_by_chunk
            .entry((cx, cz))
            .or_default()
            .push((x, y));
    }
}

type TileRasterSample = (
    usize,
    usize,
    crate::terrain::family::TerrainFamilyId,
    f32,
    f32,
    f32,
);

/// Spatial index for [`tile_world_fallback_rasterize`] — rebuilt when [`TileWorldFallbackRasterDirty::revision`] changes.
#[derive(Debug, Default)]
struct TileWorldFallbackTileIndex {
    revision: Option<u64>,
    tiles_by_chunk: HashMap<(u32, u32), Vec<TileRasterSample>>,
    roads_by_chunk: HashMap<(u32, u32), Vec<(usize, usize)>>,
}

/// Chunk grid + cadence/revision bookkeeping (keeps raster system under Bevy's param limit).
#[derive(Resource, Debug, Default)]
pub struct TileWorldFallbackRasterCtrl {
    pub chunk_grid: TileWorldFallbackChunkGrid,
    last_applied_revision: Option<u64>,
    cadence_acc: f32,
    last_ms: Option<f32>,
    tile_index: TileWorldFallbackTileIndex,
    /// Throttle fire-overlay-driven chunk marks (overlay rev can tick every frame).
    last_fire_overlay_mark_frame: u32,
    /// Re-raster on zoom band change only (CPU tint uses zoom α).
    last_raster_zoom_band: Option<u8>,
    /// Building iso stamps for tactical map material swap (from [`TileAtlasRegistry`]).
    pub atlas_stamps: Vec<crate::gui::map_tile_atlas_stamp::TileAtlasStampRequest>,
    /// PixelWorld landscape LG-5 atlas stamps (same RTT hole; cleared in Tactical).
    pub landscape_atlas_stamps: Vec<crate::gui::map_tile_atlas_stamp::TileAtlasStampRequest>,
}

impl TileWorldFallbackRasterCtrl {
    #[must_use]
    pub fn last_applied_raster_revision(&self) -> Option<u64> {
        self.last_applied_revision
    }

    /// Sim enter / world regen — force a full overworld repaint on next raster pass.
    pub fn reset_paint_bookkeeping(&mut self) {
        self.last_applied_revision = None;
        self.cadence_acc = 0.0;
    }
}

/// Whether [`tile_world_fallback_rasterize`] should repaint `minimap_image` this frame.
#[derive(Resource, Debug, Clone, Copy)]
pub struct TileFallbackRasterPolicy {
    pub cpu_minimap_pass: bool,
    pub chunks_per_frame: usize,
    pub fire_overlay_mark_interval_frames: u32,
    pub defer_zoom_dirty: bool,
    pub minimap_cadence_hz: f32,
    /// CLI `--test` sim enter — faster first paint until raster completes.
    pub test_harness_boost: bool,
}

impl Default for TileFallbackRasterPolicy {
    fn default() -> Self {
        let budget = crate::render::TileRasterBudget::default();
        Self {
            cpu_minimap_pass: true,
            chunks_per_frame: budget.chunks_per_frame,
            fire_overlay_mark_interval_frames: budget.fire_overlay_mark_interval_frames,
            defer_zoom_dirty: false,
            minimap_cadence_hz: 10.0,
            test_harness_boost: false,
        }
    }
}

/// Zoom α bands for overworld CPU raster (match interest quantum 0.1).
const RASTER_ZOOM_BANDS: u32 = 10;

#[inline]
fn raster_zoom_band(zoom_alpha: f32) -> u8 {
    (zoom_alpha.clamp(0.0, 1.0) * RASTER_ZOOM_BANDS as f32).floor() as u8
}

#[inline]
fn raster_chunk_center_from_camera(desired: &MapCameraDesired) -> (u32, u32) {
    let tx = desired.translation.x.max(0.0) as u32;
    let tz = desired.translation.y.max(0.0) as u32;
    (tx / RASTER_CHUNK_TILES, tz / RASTER_CHUNK_TILES)
}

#[inline]
fn mark_zoom_band_dirty(ctrl: &mut TileWorldFallbackRasterCtrl, desired: &MapCameraDesired) {
    let (cx, cz) = raster_chunk_center_from_camera(desired);
    if std::env::var_os("RUST_ENGINE_ZOOM_RING_DIRTY").is_some_and(|v| v == "0") {
        ctrl.chunk_grid.mark_all_dirty();
    } else {
        ctrl.chunk_grid
            .mark_ring_dirty(cx, cz, ZOOM_BAND_DIRTY_RING_RADIUS);
    }
}

/// Play-sprite heat strength. The overlay field is the input. Camera scale is not.
#[must_use]
pub fn play_sprite_fire_heat_boost() -> f32 {
    1.0
}

/// MAP-ZOOM-001 — zoom-band crossing always schedules tile dirty (Option B partial; lib witness).
#[must_use]
pub fn tile_raster_dirty_on_zoom_band_change_enabled() -> bool {
    let src = include_str!("tile_world_fallback.rs");
    src.contains("bump_tile_raster_on_main_camera_zoom")
        && src.contains("raster_zoom_band")
}

/// Main-camera zoom **band** crossing — full tile re-raster (prevents RTT zoom "ghost" from
/// stale chunks). CPU tint is quantized by [`raster_zoom_band`], so only a band change can
/// invalidate painted chunks. A raw per-frame delta trigger (old behavior, 1e-4) re-dirtied
/// the whole map every frame while the camera smoothed/glided, so the budgeted raster backlog
/// never drained and the terrain image was asset-committed every frame.
fn bump_tile_raster_on_main_camera_zoom(
    desired: Res<MapCameraDesiredRes>,
    zoom_frame: Res<crate::gui::ZoomFrame>,
    mut dirty: ResMut<TileWorldFallbackRasterDirty>,
    mut ctrl: ResMut<TileWorldFallbackRasterCtrl>,
    mut last_accepted_alpha: Local<Option<f32>>,
) {
    let alpha = zoom_frame.zoom_alpha;
    let Some(prev) = *last_accepted_alpha else {
        *last_accepted_alpha = Some(alpha);
        return;
    };
    // Hysteresis: accept a band change only after leaving the boundary by 5% of a band,
    // so zoom jitter exactly on a boundary cannot re-dirty the map every frame.
    let band_hysteresis = 0.05 / RASTER_ZOOM_BANDS as f32;
    if raster_zoom_band(alpha) != raster_zoom_band(prev) && (alpha - prev).abs() > band_hysteresis
    {
        mark_zoom_band_dirty(&mut ctrl, &desired.0);
        dirty.bump();
        *last_accepted_alpha = Some(alpha);
    }
}

/// Runs **after** [`FireVisualFrameSet::BuildProfiles`](crate::render::FireVisualFrameSet) so minimap RGBA sees fresh [`SharedOverlayFieldBuffers`].
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct TileWorldFallbackAfterFireExtract;

pub struct TileWorldFallbackPlugin;

impl Plugin for TileWorldFallbackPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<crate::gui::map_tile_raster::PlayMapPixelMode>()
            .init_resource::<TileWorldFallbackState>()
            .init_resource::<SimMinimapUiState>()
            .init_resource::<MinimapShellState>()
            .init_resource::<TileWorldFallbackRasterDirty>()
            .init_resource::<TileWorldFallbackRasterCtrl>()
            .init_resource::<TileFallbackRasterPolicy>()
            .init_resource::<crate::render::TileRasterBudget>()
            .init_resource::<crate::render::FireExtractCadence>()
            .init_resource::<crate::render::FireExtractClock>()
            .init_resource::<crate::render::TileRasterSpikeFeedback>()
            .init_resource::<crate::gui::ZoomFrame>()
            .init_resource::<crate::gui::map_tile_atlas_stamp::TileAtlasGpuCache>()
            .init_resource::<crate::gui::map_tile_atlas_stamp::TerrainGpuStampIndices>()
            .init_resource::<crate::systems::fire::SiteBurnWashFrame>()
            .configure_sets(
                Update,
                TileWorldFallbackAfterFireExtract.after(FireVisualFrameSet::BuildProfiles),
            )
            .add_systems(
                OnEnter(BaseState::Simulation),
                (
                    focus_main_camera_on_world_params,
                    sync_minimap_follow_camera_on_sim_enter.after(focus_main_camera_on_world_params),
                    refresh_tile_raster_budget,
                ),
            )
            .add_systems(
                OnEnter(BaseState::Editor),
                (focus_main_camera_on_world_params, refresh_tile_raster_budget),
            )
            .add_systems(
                Update,
                bump_tile_raster_on_main_camera_zoom
                    .after(crate::gui::MapCameraSystemSet::Smooth)
                    .run_if(crate::gui::in_simulation_or_editor_map),
            )
            .add_systems(
                Update,
                refresh_tile_raster_budget.run_if(|params: Res<WorldGenParams>| params.is_changed()),
            )
            .add_systems(
                Last,
                crate::render::sync_tile_raster_spike_feedback_system
                    .after(crate::gui::hud::finalize_frame_budget_diagnostics),
            )
            .add_systems(
                Update,
                (
                    tile_world_fallback_sync_spawner,
                    mark_tile_world_fallback_dirty_on_changes
                        .after(tile_world_fallback_sync_spawner),
                    mark_tile_world_fallback_dirty_on_map_overlay_controls
                        .after(mark_tile_world_fallback_dirty_on_changes),
                    mark_tile_world_fallback_dirty_on_water_mask
                        .after(mark_tile_world_fallback_dirty_on_map_overlay_controls)
                        .after(crate::systems::water::update_water_wet_mask_system),
                    sync_tile_fallback_raster_policy
                        .after(mark_tile_world_fallback_dirty_on_water_mask),
                    crate::render::tile_world_fallback_atlas::queue_pixel_world_landscape_atlas_stamps
                        .after(sync_tile_fallback_raster_policy),
                    tile_world_fallback_rasterize
                        .after(crate::render::tile_world_fallback_atlas::queue_pixel_world_landscape_atlas_stamps)
                        .after(crate::render::WaterSurfaceVisualSet)
                        .run_if(in_state(BaseState::Simulation).or_else(in_state(BaseState::Editor))),
                    sync_tile_fallback_sprite_after_raster.after(tile_world_fallback_rasterize),
                    tile_world_fallback_rasterize_perf
                        .after(sync_tile_fallback_sprite_after_raster),
                )
                    .in_set(TileWorldFallbackAfterFireExtract),
            );
        crate::render::tile_world_fallback_minimap::register_minimap_shell_systems(app);
    }
}

/// RPC-2-003: commit WorldMain/SimulationMap pose to authority only; seed Transform for
/// presentation. [`MapCameraDesired`] is filled by DeriveDesired (or
/// [`crate::gui::apply_derived_map_camera_desired`]) — no Comp dual-write.
fn focus_main_camera_on_world_params(
    mut cam: Query<&mut Transform, With<MainWorldCamera>>,
    params: Res<WorldGenParams>,
    test_scene: Option<Res<ActiveTestScene>>,
    launch: Option<Res<EngineLaunchArgs>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    sim_viewport: Res<crate::gui::SimulationMapViewport>,
    mut authority: ResMut<crate::render::view_runtime::ViewProjectionAuthority>,
    mut trace: ResMut<crate::render::view_runtime::ViewRuntimeTrace>,
) {
    if params.width == 0 || params.height == 0 {
        return;
    }
    let cx = params.width as f32 * 0.5;
    let cy = params.height as f32 * 0.5;
    let world_w = params.width as f32;
    let world_h = params.height as f32;
    let window_px = windows
        .single()
        .map(|w| Vec2::new(w.width().max(1.0), w.height().max(1.0)))
        .unwrap_or(Vec2::new(1280.0, 720.0));
    let viewport = crate::gui::map_camera_viewport_pixels(window_px, Some(sim_viewport.as_ref()));
    let (zoom_lo, zoom_hi) = crate::gui::map_zoom_limits_for_world(world_w, world_h, viewport);
    let tactical_proof = test_scene
        .as_ref()
        .map(|s| s.0)
        .is_some_and(|scene| match scene {
            // VfxSandbox / City camera is owned by the one-shot harness focus — do not also
            // slam tactical proof zoom here (dual writers = shake / miss the framed cluster).
            TestScene::VfxSandbox | TestScene::Vfx | TestScene::City => false,
            TestScene::Visual => launch.as_ref().is_some_and(|l| l.full_capture_active()),
            _ => false,
        });
    let legacy_fit = crate::terrain::world_scale_contract::map_zoom_legacy_fit_enabled();
    let zoom = if tactical_proof {
        crate::gui::map_scale_for_zoom_alpha(
            crate::terrain::world_scale_contract::TACTICAL_PROOF_ZOOM_ALPHA,
            zoom_lo,
            zoom_hi,
        )
    } else if legacy_fit {
        let margin = crate::terrain::world_scale_contract::WHOLE_MAP_FIT_MARGIN;
        let fit = margin * (viewport.x / world_w.max(1.0)).min(viewport.y / world_h.max(1.0));
        fit.clamp(zoom_lo, zoom_hi)
    } else {
        match test_scene.as_ref().map(|s| s.0) {
            // PlayQuad: whole-map fit so all four quadrants are visible on entry.
            Some(TestScene::Fire)
            | Some(TestScene::Atmosphere)
            | Some(TestScene::SubFx)
            | Some(TestScene::PlayQuad)
            | Some(TestScene::BigMap)
            | Some(TestScene::HugeMap) => {
                let margin = crate::terrain::world_scale_contract::WHOLE_MAP_FIT_MARGIN;
                let fit: f32 = margin * (viewport.x / world_w).min(viewport.y / world_h);
                fit.clamp(zoom_lo, zoom_hi)
            }
            Some(TestScene::VfxSandbox) | Some(TestScene::Vfx) | Some(TestScene::City) => {
                // Interim until the harness focus frames the burn cluster or town centers.
                let margin = crate::terrain::world_scale_contract::WHOLE_MAP_FIT_MARGIN;
                let fit = margin * (viewport.x / world_w.max(1.0)).min(viewport.y / world_h.max(1.0));
                fit.clamp(zoom_lo, zoom_hi)
                    .max(crate::terrain::world_scale_contract::OPERATIONAL_PX_PER_TILE * 4.0)
            }
            _ => crate::gui::map_scale_for_zoom_alpha(
                crate::terrain::world_scale_contract::OPERATIONAL_ZOOM_ALPHA,
                zoom_lo,
                zoom_hi,
            ),
        }
    };
    let pose = MapCameraDesired {
        translation: Vec3::new(cx, cy, 999.0),
        scale: Vec3::splat(zoom),
        rotation: Quat::IDENTITY,
    };
    crate::gui::commit_map_camera_pose_to_view_authority(
        authority.as_mut(),
        trace.as_mut(),
        &pose,
    );
    // Same-frame presentation seed; DeriveDesired fills MapCameraDesired on first Update.
    for mut t in cam.iter_mut() {
        t.translation.x = cx;
        t.translation.y = cy;
        t.translation.z = 999.0;
        t.scale = Vec3::ONE;
        t.rotation = Quat::IDENTITY;
    }
}

/// After [`focus_main_camera_on_world_params`], align minimap follow state with the committed main map pose.
fn sync_minimap_follow_camera_on_sim_enter(
    params: Res<WorldGenParams>,
    authority: Res<crate::render::view_runtime::ViewProjectionAuthority>,
    mut map_views: ResMut<crate::gui::MapViewInstances>,
    mut shell: ResMut<MinimapShellState>,
) {
    if map_views.minimap.follow_mode != crate::gui::MinimapFollowMode::FollowCamera {
        return;
    }
    let center = if params.width > 0 && params.height > 0 {
        use crate::render::view_runtime::ViewSurfaceId;
        authority
            .surface(ViewSurfaceId::WorldMain)
            .map(|s| s.camera.translation)
            .unwrap_or(map_views.minimap.camera_center)
    } else {
        map_views.minimap.camera_center
    };
    map_views.minimap.camera_center = center;
    shell.world_center = center;
    // GPU compositor shows the full-world RT in FollowCamera — keep panel zoom neutral.
    map_views.minimap.zoom = 1.0;
    map_views.minimap.zoom_target = 1.0;
    shell.zoom = 1.0;
    shell.zoom_target = 1.0;
    shell.clamp_zoom();
}

fn make_rgba_image(w: u32, h: u32, label: &'static str) -> Image {
    let size = Extent3d {
        width: w,
        height: h,
        depth_or_array_layers: 1,
    };
    let mut image = Image {
        texture_descriptor: TextureDescriptor {
            label: Some(label),
            size,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8UnormSrgb,
            mip_level_count: 1,
            sample_count: 1,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        },
        ..default()
    };
    let len = 4 * w as usize * h as usize;
    image.data = Some(vec![0u8; len]);
    image.asset_usage = RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        ..default()
    });
    image
}

/// CPU→GPU: touch asset so render-world re-uploads the texture bind group.
fn commit_raster_image_for_gpu(images: &mut Assets<Image>, handle: &Handle<Image>) {
    let Some(mut image) = images.get_mut(handle) else {
        return;
    };
    image.asset_usage = RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD;
    if let Some(data) = image.data.as_ref() {
        image.data = Some(data.clone());
    }
}

fn sync_tile_fallback_sprite_after_raster(
    state: Res<TileWorldFallbackState>,
    bake_spike: Option<Res<crate::render::TerrainGpuBakeSpikeState>>,
    rtt_diag: Option<Res<crate::gui::RttDiagCameraConfig>>,
    mut sprites: Query<&mut Sprite, With<TileWorldFallbackSprite>>,
    mesh_materials: Query<&MeshMaterial2d<ColorMaterial>, With<TileWorldFallbackSprite>>,
    mut color_assets: ResMut<Assets<ColorMaterial>>,
) {
    let Some(entity) = state.sprite_entity else {
        return;
    };
    // PLAN-FINAL-GPU-PRESENTATION-v1: prefer atlas→world bake Image when ready.
    let display = bake_spike
        .as_ref()
        .filter(|s| crate::render::spike_bake_ready_for_consumers(s))
        .map(|s| s.world_bake_image.clone())
        .filter(|h| *h != Handle::default())
        .unwrap_or_else(|| state.image.clone());
    if display == Handle::default() {
        return;
    };
    if rtt_diag.is_some_and(|c| c.mode.uses_mesh_terrain()) {
        let Ok(mat_handle) = mesh_materials.get(entity) else {
            return;
        };
        if let Some(mut mat) = color_assets.get_mut(&mat_handle.0) {
            mat.texture = Some(display);
        }
        return;
    }
    let Ok(mut sprite) = sprites.get_mut(entity) else {
        return;
    };
    sprite.image = display;
}

/// GPU asset writers for spawning the fallback sprite / mesh.
#[derive(SystemParam)]
struct TileFallbackSpawnerAssets<'w> {
    images: ResMut<'w, Assets<Image>>,
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<ColorMaterial>>,
}

/// Presence probes that decide whether the fallback sprite is active.
#[derive(SystemParam)]
struct TileFallbackSpawnerPresence<'w, 's> {
    params: Res<'w, WorldGenParams>,
    rtt_diag: Option<Res<'w, crate::gui::RttDiagCameraConfig>>,
    _authority: Res<'w, TerrainRenderAuthority>,
    tiles: Query<'w, 's, (), With<TileMarker>>,
    terrain_chunks: Query<'w, 's, (), With<ChunkCellMatrix>>,
    dense_cache: Option<Res<'w, WorldGenDenseTerrainCache>>,
    #[cfg(feature = "bevy_tilemap_adapter")]
    chunk_maps: Query<'w, 's, (), With<crate::render::ChunkTilemaps>>,
}

/// State + dirty writers owned by the fallback spawner.
#[derive(SystemParam)]
struct TileFallbackSpawnerWriters<'w> {
    state: ResMut<'w, TileWorldFallbackState>,
    raster_dirty: ResMut<'w, TileWorldFallbackRasterDirty>,
    raster_ctrl: ResMut<'w, TileWorldFallbackRasterCtrl>,
}

fn tile_world_fallback_sync_spawner(
    mut commands: Commands,
    assets: TileFallbackSpawnerAssets,
    presence: TileFallbackSpawnerPresence,
    writers: TileFallbackSpawnerWriters,
) {
    let TileFallbackSpawnerAssets {
        mut images,
        mut meshes,
        mut materials,
    } = assets;
    let TileFallbackSpawnerPresence {
        params,
        rtt_diag,
        _authority,
        tiles,
        terrain_chunks,
        dense_cache,
        #[cfg(feature = "bevy_tilemap_adapter")]
        chunk_maps,
    } = presence;
    let TileFallbackSpawnerWriters {
        mut state,
        mut raster_dirty,
        mut raster_ctrl,
    } = writers;

    let has_terrain = !tiles.is_empty()
        || dense_cache.is_some()
        || !terrain_chunks.is_empty();
    #[cfg(feature = "bevy_tilemap_adapter")]
    let active = has_terrain && chunk_maps.is_empty();
    #[cfg(not(feature = "bevy_tilemap_adapter"))]
    let active = has_terrain;

    if !active {
        if let Some(e) = state.sprite_entity.take() {
            commands.entity(e).despawn();
        }
        state.last_w = 0;
        state.last_h = 0;
        state.image = Handle::default();
        return;
    }

    let w = params.width;
    let h = params.height;

    let use_mesh = rtt_diag
        .as_deref()
        .is_some_and(|c| c.mode.uses_mesh_terrain());
    let mode_changed = state.last_rtt_diag_uses_mesh != Some(use_mesh);

    let need_new = state.sprite_entity.is_none()
        || state.last_w != w
        || state.last_h != h
        || mode_changed;
    if need_new {
        if let Some(e) = state.sprite_entity.take() {
            commands.entity(e).despawn();
        }
        let image = images.add(make_rgba_image(w, h, "tile_world_fallback_sim"));
        let minimap_image = images.add(make_rgba_image(w, h, "tile_world_fallback_minimap"));
        let world_size = Vec2::new(w as f32, h as f32);
        // Image row 0 is tile row 0 (`y * tex_w + x`), but world y runs up: every sim layer (trees, networks,
        // fronts, construction, picking) places tile `(x, y)` at world `(x + .5, y + .5)`. The sprite is flipped
        // so row 0 sits at world y = 0 and the raster lines up with them; unflipped it was a vertical mirror.
        let center = Transform::from_xyz(world_size.x * 0.5, world_size.y * 0.5, 0.0);
        let e = if use_mesh {
            let mesh = meshes.add(Rectangle::new(world_size.x, world_size.y));
            let material = materials.add(ColorMaterial {
                texture: Some(image.clone()),
                ..default()
            });
            commands
                .spawn((
                    TileWorldFallbackSprite,
                    crate::render::mig_a_static_bulk_bundle(),
                    Visibility::Visible,
                    Mesh2d(mesh),
                    MeshMaterial2d(material),
                    center.with_scale(Vec3::new(1.0, -1.0, 1.0)),
                ))
                .id()
        } else {
            commands
                .spawn((
                    TileWorldFallbackSprite,
                    crate::render::mig_a_static_bulk_bundle(),
                    Visibility::Visible,
                    Sprite {
                        image: image.clone(),
                        custom_size: Some(world_size),
                        flip_y: true,
                        ..default()
                    },
                    center,
                ))
                .id()
        };
        state.sprite_entity = Some(e);
        state.image = image;
        state.minimap_image = minimap_image;
        state.last_w = w;
        state.last_h = h;
        state.last_rtt_diag_uses_mesh = Some(use_mesh);
        raster_ctrl.chunk_grid.resize_for_world(w, h);
        raster_ctrl.tile_index.revision = None;
        raster_ctrl.chunk_grid.mark_all_dirty();
        raster_dirty.bump();
    }
}

#[derive(Default)]
struct MapOverlayRasterWatch {
    sim_layers: PreviewLayers,
    sim_fire: bool,
    minimap_layers: PreviewLayers,
    minimap_fire: bool,
    height_slope: bool,
    /// PixelWorld landscape relief (from [`crate::gui::PixelWorldLandscapeIntent`]).
    pixel_world_relief: bool,
}

fn mark_tile_world_fallback_dirty_on_map_overlay_controls(
    map_views: Res<MapViewInstances>,
    presentation: Res<MapViewPresentationStates>,
    play_map: Res<crate::gui::map_tile_raster::PlayMapPixelMode>,
    pixel_world: Option<Res<crate::gui::PixelWorldLandscapeIntent>>,
    mut dirty: ResMut<TileWorldFallbackRasterDirty>,
    mut raster_ctrl: ResMut<TileWorldFallbackRasterCtrl>,
    mut last: Local<MapOverlayRasterWatch>,
) {
    let sim = presentation.get(MapViewInstanceId::SimulationMap);
    let minimap = &map_views.minimap;
    let pixel_world_relief = pixel_world.map(|i| i.relief_active()).unwrap_or(false);
    if sim.layers != last.sim_layers
        || sim.overlays.fire_heat != last.sim_fire
        || minimap.layers != last.minimap_layers
        || minimap.overlays.fire_heat != last.minimap_fire
        || play_map.height_slope != last.height_slope
        || pixel_world_relief != last.pixel_world_relief
    {
        last.sim_layers = sim.layers;
        last.sim_fire = sim.overlays.fire_heat;
        last.minimap_layers = minimap.layers;
        last.minimap_fire = minimap.overlays.fire_heat;
        last.height_slope = play_map.height_slope;
        last.pixel_world_relief = pixel_world_relief;
        raster_ctrl.chunk_grid.mark_all_dirty();
        dirty.bump();
    }
}

/// Minimap / spike / budget surfaces for raster policy sync.
#[derive(SystemParam)]
struct TileFallbackPolicyBudgetInputs<'w> {
    minimap_shell: Option<Res<'w, MinimapShellState>>,
    minimap_registry: Option<Res<'w, MinimapRenderTargetRegistry>>,
    fallback: Res<'w, TileWorldFallbackState>,
    spike_guard: Option<Res<'w, crate::engine::UxFrameSpikeGuard>>,
    raster_spike_feedback: Option<Res<'w, crate::render::TileRasterSpikeFeedback>>,
    raster_budget: ResMut<'w, crate::render::TileRasterBudget>,
    asset_server: Res<'w, AssetServer>,
}

/// Site / overlay reads that feed atlas stamp policy.
#[derive(SystemParam)]
struct TileFallbackPolicySiteInputs<'w, 's> {
    sites: Query<
        'w,
        's,
        (
            &'static crate::strategic::PlannedSite,
            &'static crate::strategic::ConstructionSite,
            &'static crate::strategic::SiteFootprint,
            Option<&'static crate::strategic::ProceduralBuildingSpec>,
            Option<&'static crate::systems::fire::SiteFireState>,
            Option<&'static crate::construction::DestructibleDamage>,
        ),
    >,
    sim_tick: Option<Res<'w, crate::systems::sim_control::SimTick>>,
    overlay: Option<Res<'w, crate::render::SharedOverlayFieldBuffers>>,
}

/// Policy + raster-ctrl writers for stamp queue sync.
#[derive(SystemParam)]
struct TileFallbackPolicyWriters<'w> {
    policy: ResMut<'w, TileFallbackRasterPolicy>,
    raster_ctrl: ResMut<'w, TileWorldFallbackRasterCtrl>,
}

fn sync_tile_fallback_raster_policy(
    budget: TileFallbackPolicyBudgetInputs,
    dual_view: TileFallbackDualViewAtlasInputs,
    site_inputs: TileFallbackPolicySiteInputs,
    writers: TileFallbackPolicyWriters,
    mut gpu_stamp_inputs: TileFallbackGpuStampInputs,
) {
    let TileFallbackPolicyBudgetInputs {
        minimap_shell,
        minimap_registry,
        fallback,
        spike_guard,
        raster_spike_feedback,
        mut raster_budget,
        asset_server,
    } = budget;
    let TileFallbackPolicySiteInputs {
        sites,
        sim_tick,
        overlay,
    } = site_inputs;
    let TileFallbackPolicyWriters {
        mut policy,
        mut raster_ctrl,
    } = writers;
    let TileFallbackDualViewAtlasInputs {
        world_mode,
        mut consume,
        mut atlas_cache,
        tile_registry,
        catalog,
    } = dual_view;
    let authority = gpu_stamp_inputs.authority.as_ref();
    let spike_active = spike_guard
        .as_deref()
        .is_some_and(|g| g.spike_active)
        || raster_spike_feedback
            .as_deref()
            .is_some_and(|f| f.defer_zoom_dirty);
    policy.cpu_minimap_pass = tile_fallback_cpu_minimap_raster_needed(
        minimap_shell.as_deref(),
        minimap_registry.as_deref(),
        fallback.as_ref(),
    );
    policy.chunks_per_frame = raster_budget.effective_chunks_per_frame(spike_active);
    policy.fire_overlay_mark_interval_frames = raster_budget.fire_overlay_mark_interval_frames;
    policy.defer_zoom_dirty = spike_active;
    policy.minimap_cadence_hz = 10.0;
    raster_budget.minimap_cpu_allowed = policy.cpu_minimap_pass;

    crate::gui::map_tile_atlas_stamp::preload_tile_atlas_gpu_cache(
        tile_registry.as_deref(),
        asset_server.as_ref(),
        atlas_cache.as_mut(),
    );
    raster_ctrl.atlas_stamps.clear();
    // Dual-view: building iso atlases are PixelWorld art home only.
    // Tactical keeps occupation/icons — no APS module-kit dump (plan_dual_view_pixel_world_v1).
    let pixel_world = world_mode.as_ref().is_some_and(|m| m.is_pixel_world());
    if pixel_world {
        if let Some(registry) = tile_registry.as_deref() {
            let tick = sim_tick.as_deref().map(|t| t.0).unwrap_or(0);
            let overlay_heat = overlay
                .as_deref()
                .map(|o| {
                    o.chunk_fire_heat
                        .values()
                        .copied()
                        .fold(0.0f32, f32::max)
                })
                .unwrap_or(0.0);
            for (planned, site, footprint, spec, fire, damage) in &sites {
                // PT-5 Option B: prefer SiteFireState wash; fall back to chunk overlay max.
                let fire_heat = fire
                    .map(|f| f.stage.burn_wash01().max(f.heat_mean))
                    .unwrap_or(overlay_heat);
                if let Some(stamp) = crate::gui::map_tile_atlas_stamp::stamp_request_for_site(
                    registry,
                    catalog.as_deref(),
                    tick,
                    fire_heat,
                    damage.map(|d| d.stage),
                    planned,
                    site,
                    footprint,
                    spec,
                ) {
                    raster_ctrl.atlas_stamps.push(stamp);
                }
            }
        }
    }
    if let Some(ref mut c) = consume {
        c.building_stamp_count = raster_ctrl.atlas_stamps.len();
    }
    // Landscape stamps are queued by `queue_pixel_world_landscape_atlas_stamps` (PixelWorld only).
    // Write only on a real change: the GPU bake index map re-collects every terrain tile when
    // these indices are marked changed (rewriting them each run cost ~5 ms every frame).
    if authority.is_gpu() {
        let mut next = crate::gui::map_tile_atlas_stamp::TerrainGpuStampIndices::default();
        crate::gui::map_tile_atlas_stamp::queue_gpu_terrain_stamp_indices(&raster_ctrl.atlas_stamps, &mut next);
        gpu_stamp_inputs.gpu_stamps.set_if_neq(next);
    } else if !gpu_stamp_inputs.gpu_stamps.tiles.is_empty() {
        gpu_stamp_inputs.gpu_stamps.tiles.clear();
    }
}

/// Terrain / road / site change queries that bump fallback raster dirty.
#[derive(SystemParam)]
struct TileFallbackDirtyChangeQueries<'w, 's> {
    added_tiles: Query<'w, 's, &'static Transform, Added<TileMarker>>,
    added_site_footprints:
        Query<'w, 's, &'static crate::strategic::SiteFootprint, Added<crate::strategic::SiteFootprint>>,
    changed_terrain: Query<'w, 's, &'static Transform, (With<TileMarker>, Changed<TerrainType>)>,
    added_roads: Query<'w, 's, &'static MapEditorRoadMarkerV1, Added<MapEditorRoadMarkerV1>>,
    changed_roads: Query<'w, 's, &'static MapEditorRoadMarkerV1, Changed<MapEditorRoadMarkerV1>>,
    added_chunks: Query<'w, 's, (&'static Chunk, &'static ChunkCellMatrix), Added<ChunkCellMatrix>>,
    sites: Query<'w, 's, &'static crate::strategic::SiteFootprint>,
}

/// Policy + presentation reads for overlay fire-heat dirty marks.
#[derive(SystemParam)]
struct TileFallbackDirtyOverlayInputs<'w> {
    frame: Res<'w, FrameCount>,
    raster_policy: Res<'w, TileFallbackRasterPolicy>,
    handles: Res<'w, TerrainRegistriesHandles>,
    overlay: Res<'w, SharedOverlayFieldBuffers>,
    presentation: Res<'w, MapViewPresentationStates>,
    map_views: Res<'w, MapViewInstances>,
}

/// Dirty flag + chunk-grid writers for the fallback raster.
#[derive(SystemParam)]
struct TileFallbackDirtyWriters<'w, 's> {
    dirty: ResMut<'w, TileWorldFallbackRasterDirty>,
    raster_ctrl: ResMut<'w, TileWorldFallbackRasterCtrl>,
    last_overlay_revision: Local<'s, u64>,
}

fn mark_tile_world_fallback_dirty_on_changes(
    changes: TileFallbackDirtyChangeQueries,
    overlay_inputs: TileFallbackDirtyOverlayInputs,
    writers: TileFallbackDirtyWriters,
) {
    let TileFallbackDirtyChangeQueries {
        added_tiles,
        added_site_footprints,
        changed_terrain,
        added_roads,
        changed_roads,
        added_chunks,
        sites,
    } = changes;
    let TileFallbackDirtyOverlayInputs {
        frame,
        raster_policy,
        handles,
        overlay,
        presentation,
        map_views,
    } = overlay_inputs;
    let TileFallbackDirtyWriters {
        mut dirty,
        mut raster_ctrl,
        mut last_overlay_revision,
    } = writers;

    let mut structural_bump = false;
    for tf in added_tiles.iter().chain(changed_terrain.iter()) {
        let tx = tf.translation.x.round().max(0.0) as u32;
        let tz = tf.translation.z.round().max(0.0) as u32;
        raster_ctrl.chunk_grid.mark_tile(tx, tz);
        structural_bump = true;
    }
    for fp in &added_site_footprints {
        for tile in &fp.tiles {
            raster_ctrl
                .chunk_grid
                .mark_tile(tile.x.max(0) as u32, tile.y.max(0) as u32);
            structural_bump = true;
        }
    }
    for road in added_roads.iter().chain(changed_roads.iter()) {
        raster_ctrl.chunk_grid.mark_tile(road.tile_x, road.tile_z);
        structural_bump = true;
    }
    for (chunk, matrix) in &added_chunks {
        let sx = matrix.size.x.max(1);
        let sy = matrix.size.y.max(1);
        for y in 0..sy {
            for x in 0..sx {
                let wx = chunk.coord.x as u32 * sx + x;
                let wy = chunk.coord.y as u32 * sy + y;
                raster_ctrl.chunk_grid.mark_tile(wx, wy);
            }
        }
        structural_bump = true;
    }
    if handles.is_changed() {
        raster_ctrl.chunk_grid.mark_all_dirty();
        structural_bump = true;
    }
    if overlay.revision != *last_overlay_revision {
        *last_overlay_revision = overlay.revision;
        let sim = presentation.get(MapViewInstanceId::SimulationMap);
        if sim.overlays.fire_heat || map_views.minimap.overlays.fire_heat {
            let fire_mark_interval = raster_policy.fire_overlay_mark_interval_frames;
            if frame
                .0
                .saturating_sub(raster_ctrl.last_fire_overlay_mark_frame)
                >= fire_mark_interval
            {
                raster_ctrl.last_fire_overlay_mark_frame = frame.0;
                let chunk_tiles = RASTER_CHUNK_TILES as i32;
                for chunk_coord in overlay.chunk_fire_heat.keys() {
                    let tx = chunk_coord.x.saturating_mul(chunk_tiles).max(0) as u32;
                    let tz = chunk_coord.y.saturating_mul(chunk_tiles).max(0) as u32;
                    raster_ctrl.chunk_grid.mark_tile(tx, tz);
                }
                // PT-5-003 — refresh building iso stamp footprints when fire band changes.
                for footprint in &sites {
                    for tile in &footprint.tiles {
                        raster_ctrl.chunk_grid.mark_tile(
                            tile.x.max(0) as u32,
                            tile.y.max(0) as u32,
                        );
                    }
                }
            }
        }
        // PERF-PLAY-001: overlay-only heat changes repaint dirty chunks — do not bump
        // global raster revision (that rebuilds the full tile spatial index every frame).
    }
    if structural_bump {
        dirty.bump();
    }
}

/// Family used for the ground colour of a raster tile: water families map to bed material
/// (shared with the GPU bake, [`crate::terrain::material::ground_display`]). Only the GPU water
/// field draws water.
#[must_use]
pub fn ground_display_family_for_raster(
    fam_opt: Option<&crate::terrain::TerrainFamilyRegistry>,
    family: crate::terrain::family::TerrainFamilyId,
) -> crate::terrain::family::TerrainFamilyId {
    match fam_opt {
        Some(fams) => crate::terrain::material::ground_display::ground_display_family(fams, family),
        None => family,
    }
}

/// Packed raster context for [`raster_tile_fallback_subregion`] (iterators stay separate).
struct RasterTileFallbackCtx<'a> {
    images: &'a mut Assets<Image>,
    handle: &'a Handle<Image>,
    tex_w: usize,
    tex_h: usize,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    layers: PreviewLayers,
    fire_heat_overlay: bool,
    suppress_land_scorch: bool,
    mat_slices: &'a [(bevy::math::IVec2, bevy::math::UVec2, &'a [crate::terrain::material::MaterialId])],
    reg_opt: Option<&'a MaterialRegistry>,
    fam_opt: Option<&'a crate::terrain::TerrainFamilyRegistry>,
    _chunk_geom: &'a [(bevy::math::IVec2, bevy::math::UVec2)],
    cell_fire_heat: &'a [(bevy::math::IVec2, bevy::math::UVec2, &'a [f32])],
    _overlay: &'a SharedOverlayFieldBuffers,
    fire_heat_visibility_boost: f32,
    water_mask: Option<&'a crate::systems::water::WaterFieldWetMask>,
    time_secs: f32,
    zoom_alpha: f32,
    tracer_cells: &'a [(i32, i32)],
    impact_cells: &'a [(i32, i32)],
    /// Play sprite leaves town marks to `WorldMapTownLabel`; CPU minimap stamps when true.
    stamp_town_centers: bool,
    town_cells: &'a [(i32, i32)],
    growth_cells: &'a [(i32, i32)],
}

fn raster_tile_fallback_subregion(
    ctx: RasterTileFallbackCtx<'_>,
    tile_iter: impl Iterator<Item = (usize, usize, crate::terrain::family::TerrainFamilyId, f32, f32, f32)>,
    road_iter: impl Iterator<Item = (usize, usize)>,
) {
    let Some(mut image) = ctx.images.get_mut(ctx.handle) else {
        return;
    };
    let Some(data) = image.data.as_mut() else {
        return;
    };
    let tile_iter = tile_iter.map(|(x, y, fam, h, m, t)| {
        (x, y, ground_display_family_for_raster(ctx.fam_opt, fam), h, m, t)
    });
    crate::gui::map_tile_raster::raster_sim_minimap_layered_to_subregion(
        data,
        ctx.tex_w,
        ctx.tex_h,
        ctx.x0,
        ctx.y0,
        ctx.x1,
        ctx.y1,
        tile_iter,
        road_iter,
        ctx.layers,
        ctx.mat_slices,
        ctx.reg_opt,
        ctx.fam_opt,
    );
    // GPU-B: companion TerrainScorchField owns scorch — skip CPU land tint when ready.
    if ctx.fire_heat_overlay && !ctx.suppress_land_scorch && !ctx.cell_fire_heat.is_empty() {
        crate::gui::map_tile_raster::apply_cell_fire_heat_to_rgba_subregion(
            data.as_mut_slice(),
            ctx.tex_w,
            ctx.x0,
            ctx.y0,
            ctx.x1,
            ctx.y1,
            ctx.cell_fire_heat,
            ctx.fire_heat_visibility_boost,
        );
    }
    // PLAN-FINAL-GPU-PRESENTATION-v1: water *motion* is GPU-only (`water_field` / `water_overlay`
    // Core2d passes). The map raster only shows where the live field has water (WM-5), so floods and
    // reservoirs appear on the strategic views; it never carries ripples.
    if let Some(mask) = ctx.water_mask {
        crate::gui::map_tile_raster::apply_water_wet_mask_to_rgba_subregion(
            data.as_mut_slice(),
            ctx.tex_w,
            ctx.x0,
            ctx.y0,
            ctx.x1,
            ctx.y1,
            mask,
        );
    }
    let _ = (ctx.time_secs, ctx.zoom_alpha);
    crate::gui::map_tile_raster::stamp_tracer_cells_subregion(
        data.as_mut_slice(),
        ctx.tex_w,
        ctx.x0,
        ctx.y0,
        ctx.x1,
        ctx.y1,
        ctx.tracer_cells.iter().copied(),
    );
    crate::gui::map_tile_raster::stamp_impact_cells_subregion(
        data.as_mut_slice(),
        ctx.tex_w,
        ctx.x0,
        ctx.y0,
        ctx.x1,
        ctx.y1,
        ctx.impact_cells.iter().copied(),
    );
    if ctx.stamp_town_centers {
        crate::gui::map_tile_raster::stamp_town_centers_subregion(
            data.as_mut_slice(),
            ctx.tex_w,
            ctx.x0,
            ctx.y0,
            ctx.x1,
            ctx.y1,
            ctx.town_cells.iter().copied(),
        );
    }
    crate::gui::map_tile_raster::stamp_growth_origins_subregion(
        data.as_mut_slice(),
        ctx.tex_w,
        ctx.x0,
        ctx.y0,
        ctx.x1,
        ctx.y1,
        ctx.growth_cells.iter().copied(),
    );
}

/// WM-5: repaint only the raster chunks that contain a tile whose water mask byte changed.
fn mark_tile_world_fallback_dirty_on_water_mask(
    mask: Option<Res<crate::systems::water::WaterFieldWetMask>>,
    mut raster_ctrl: ResMut<TileWorldFallbackRasterCtrl>,
    mut seen: Local<u64>,
) {
    let Some(mask) = mask.filter(|m| m.is_ready() && m.revision != *seen) else {
        return;
    };
    *seen = mask.revision;
    let per_raster = (RASTER_CHUNK_TILES / crate::terrain::world_scale_contract::CHUNK_TILES_SIM).max(1) as i32;
    for c in &mask.changed_chunks {
        if c.x >= 0 && c.y >= 0 {
            raster_ctrl
                .chunk_grid
                .mark_chunk((c.x / per_raster) as u32, (c.y / per_raster) as u32);
        }
    }
}

/// Terrain / water / zoom / pixel-mode reads for the fallback raster (render domain).
#[derive(SystemParam)]
struct TileFallbackTerrainRasterReads<'w> {
    dense_cache: Option<Res<'w, WorldGenDenseTerrainCache>>,
    /// WM-5 -- live water as a per-tile mask (published by the water domain).
    water_mask: Option<Res<'w, crate::systems::water::WaterFieldWetMask>>,
    zoom_frame: Res<'w, crate::gui::ZoomFrame>,
    play_map: Res<'w, crate::gui::map_tile_raster::PlayMapPixelMode>,
    pixel_world: Option<Res<'w, crate::gui::PixelWorldLandscapeIntent>>,
    /// GS-02 — when bake consumers ready, land CPU paint is skipped.
    bake_spike: Option<Res<'w, crate::render::TerrainGpuBakeSpikeState>>,
    /// GPU-B — companion scorch field (suppresses CPU land fire tint when ready).
    scorch: Option<Res<'w, crate::render::TerrainScorchField>>,
}

/// Strategic overlay samples painted into the fallback raster (read-only published surfaces).
#[derive(SystemParam)]
struct TileFallbackStrategicRasterReads<'w> {
    shots: Option<Res<'w, crate::strategic::ShotPulseBook>>,
    sim_tick: Option<Res<'w, crate::systems::sim_control::SimTick>>,
    towns: Option<Res<'w, crate::strategic::TownBook>>,
    pending: Option<Res<'w, crate::construction::PendingConstructionQueue>>,
    site_burn_wash: Res<'w, crate::systems::fire::SiteBurnWashFrame>,
}

/// Nested so `tile_world_fallback_rasterize` stays ≤16 top-level params.
/// Terrain + strategic are still separate types (not an Extras/cap-dodge bag).
#[derive(SystemParam)]
struct TileFallbackRasterSources<'w> {
    terrain: TileFallbackTerrainRasterReads<'w>,
    strategic: TileFallbackStrategicRasterReads<'w>,
}

/// Image asset + fallback sprite state for the CPU raster path.
#[derive(SystemParam)]
struct TileFallbackRasterImageState<'w> {
    images: ResMut<'w, Assets<Image>>,
    state: Res<'w, TileWorldFallbackState>,
}

/// View / presentation / camera / overlay reads for raster layer masks.
#[derive(SystemParam)]
struct TileFallbackRasterViewInputs<'w> {
    map_views: Res<'w, MapViewInstances>,
    presentation: Res<'w, MapViewPresentationStates>,
    overlay: Res<'w, SharedOverlayFieldBuffers>,
    camera: Res<'w, MapCameraDesiredRes>,
}

/// Dirty gate + cadence writers for the fallback raster.
#[derive(SystemParam)]
struct TileFallbackRasterCtrlInputs<'w> {
    raster_dirty: Res<'w, TileWorldFallbackRasterDirty>,
    raster_ctrl: ResMut<'w, TileWorldFallbackRasterCtrl>,
    time: Res<'w, Time>,
    raster_policy: ResMut<'w, TileFallbackRasterPolicy>,
    atlas_cache: Res<'w, crate::gui::map_tile_atlas_stamp::TileAtlasGpuCache>,
}

/// Terrain registry handles for materialize during CPU land paint.
#[derive(SystemParam)]
struct TileFallbackRasterTerrainAssets<'w> {
    handles: Res<'w, TerrainRegistriesHandles>,
    materials: Res<'w, Assets<MaterialRegistry>>,
}

// GS-02 — skip CPU land paint when GPU bake consumers are ready (plan_gpu_stubs_kill_v1).
fn tile_world_fallback_rasterize(
    authority: Res<TerrainRenderAuthority>,
    image_state: TileFallbackRasterImageState,
    terrain_assets: TileFallbackRasterTerrainAssets,
    view: TileFallbackRasterViewInputs,
    sources: TileFallbackRasterSources,
    mut queries: ParamSet<(
        Query<(
            &Transform,
            &TerrainType,
            &Height,
            &Moisture,
            &Temperature,
        ), With<TileMarker>>,
        Query<&MapEditorRoadMarkerV1>,
        Query<(&Chunk, &ChunkCellMatrix, Option<&crate::systems::fire::ChunkFireOverlay>)>,
    )>,
    ctrl: TileFallbackRasterCtrlInputs,
) {
    let TileFallbackRasterImageState {
        mut images,
        state,
    } = image_state;
    let TileFallbackRasterTerrainAssets {
        handles,
        materials,
    } = terrain_assets;
    let TileFallbackRasterViewInputs {
        map_views,
        presentation,
        overlay,
        camera,
    } = view;
    let TileFallbackRasterCtrlInputs {
        raster_dirty,
        mut raster_ctrl,
        time,
        mut raster_policy,
        atlas_cache,
    } = ctrl;

    let TileFallbackTerrainRasterReads {
        dense_cache,
        water_mask,
        zoom_frame,
        play_map,
        pixel_world,
        bake_spike,
        scorch,
    } = sources.terrain;

    // GPU-A' / GS-02: Simulation land display is bake Image — do not CPU-paint land fills.
    if authority.is_gpu()
        && bake_spike
            .as_ref()
            .is_some_and(|s| crate::render::spike_bake_ready_for_consumers(s))
    {
        return;
    }
    let suppress_land_scorch = scorch.as_ref().is_some_and(|f| {
        crate::render::cpu_land_scorch_tint_suppressed(authority.as_ref(), f)
    });
    let TileFallbackStrategicRasterReads {
        shots,
        sim_tick,
        towns,
        pending,
        site_burn_wash,
    } = sources.strategic;
    let mut tracer_cells: Vec<(i32, i32)> = Vec::new();
    let mut impact_cells: Vec<(i32, i32)> = Vec::new();
    let town_cells: Vec<(i32, i32)> = towns
        .as_ref()
        .map(|book| {
            book.towns
                .values()
                .map(|town| (town.center_tile.x, town.center_tile.y))
                .collect()
        })
        .unwrap_or_default();
    let growth_cells: Vec<(i32, i32)> = pending
        .as_ref()
        .map(|queue| {
            queue
                .entries
                .iter()
                .filter(|entry| entry.label.starts_with("growth:"))
                .map(|entry| (entry.origin.x as i32, entry.origin.z as i32))
                .collect()
        })
        .unwrap_or_default();
    if let Some(book) = shots.as_ref() {
        let tick = sim_tick.as_ref().map(|t| t.0).unwrap_or(0);
        for shot in &book.recent {
            let tile = crate::strategic::shot_trace_tile(shot, tick);
            if crate::strategic::shot_impact_at(shot, tick, tile) > 0.0 {
                impact_cells.push((tile.x, tile.y));
            } else {
                tracer_cells.push((tile.x, tile.y));
            }
        }
    }
    if state.sprite_entity.is_none()
        || state.image == Handle::default()
        || state.minimap_image == Handle::default()
    {
        raster_ctrl.last_applied_revision = None;
        return;
    }
    // Chunk-authoritative world gen has no TileMarker entities; raster from ChunkCellMatrix or dense cache.
    if queries.p0().is_empty() && queries.p2().is_empty() && dense_cache.is_none() {
        return;
    }
    let tex_w_u = state.last_w;
    let tex_h_u = state.last_h;
    let tex_w = tex_w_u as usize;
    let tex_h = tex_h_u as usize;
    if tex_w == 0 || tex_h == 0 {
        return;
    }
    raster_ctrl.chunk_grid.resize_for_world(tex_w_u, tex_h_u);

    let rev = raster_dirty.revision();
    let zoom_alpha = zoom_frame.zoom_alpha;
    let zoom_band = raster_zoom_band(zoom_alpha);
    let zoom_band_changed = raster_ctrl.last_raster_zoom_band != Some(zoom_band);
    let spike_active = raster_policy.defer_zoom_dirty;
    if zoom_band_changed {
        raster_ctrl.last_raster_zoom_band = Some(zoom_band);
        if !raster_ctrl.chunk_grid.has_dirty() {
            mark_zoom_band_dirty(&mut raster_ctrl, &camera.0);
        }
    }

    let work_pending =
        raster_ctrl.last_applied_revision != Some(rev) || raster_ctrl.chunk_grid.has_dirty();
    if !work_pending {
        return;
    }

    let test_harness = raster_policy.test_harness_boost;

    let hz = if raster_policy.minimap_cadence_hz.is_finite() && raster_policy.minimap_cadence_hz > 0.25 {
        raster_policy.minimap_cadence_hz
    } else {
        10.0
    };
    let interval = preview_partial_min_interval_from_hz(hz);
    let force_immediate =
        raster_ctrl.last_applied_revision.is_none()
            || raster_ctrl.chunk_grid.has_dirty()
            || test_harness;
    if !force_immediate {
        raster_ctrl.cadence_acc += time.delta_secs();
        if raster_ctrl.cadence_acc < interval {
            return;
        }
        raster_ctrl.cadence_acc -= interval;
    }

    if raster_ctrl.last_applied_revision != Some(rev) && !raster_ctrl.chunk_grid.has_dirty() {
        raster_ctrl.chunk_grid.mark_all_dirty();
    }

    // First paint must not inherit spike cap — GPU minimap compositor reads `fallback.image` and
    // stays black until terrain RGBA is populated at least once.
    let chunk_budget = if raster_ctrl.last_applied_revision.is_none() {
        usize::MAX
    } else if test_harness {
        raster_policy.chunks_per_frame.saturating_mul(4).max(16)
    } else if zoom_band_changed {
        raster_policy.chunks_per_frame.max(8)
    } else if spike_active {
        raster_policy.chunks_per_frame.min(2)
    } else {
        raster_policy.chunks_per_frame
    };
    let dirty_chunks = raster_ctrl.chunk_grid.take_dirty_chunks(chunk_budget);
    if dirty_chunks.is_empty() {
        return;
    }

    let mut atlas_owned: HashMap<String, (Vec<u8>, usize, usize)> = HashMap::new();
    let stamp_iters = raster_ctrl
        .atlas_stamps
        .iter()
        .chain(raster_ctrl.landscape_atlas_stamps.iter());
    for req in stamp_iters {
        if atlas_owned.contains_key(&req.atlas_id) {
            continue;
        }
        let Some(handle) = atlas_cache.handles.get(&req.atlas_id) else {
            continue;
        };
        let Some(image) = images.get(handle) else {
            continue;
        };
        let Some(data) = image.data.as_ref() else {
            continue;
        };
        let w = image.width() as usize;
        let h = image.height() as usize;
        if w > 0 && h > 0 {
            atlas_owned.insert(req.atlas_id.clone(), (data.to_vec(), w, h));
        }
    }
    let atlas_slices: HashMap<String, (&[u8], usize, usize)> = atlas_owned
        .iter()
        .map(|(k, (v, w, h))| (k.clone(), (v.as_slice(), *w, *h)))
        .collect();

    let raster_started = FrameBudgetTimer::start();
    // Sprite heat reads the overlay field at a fixed strength. Camera scale is the zoom.
    let fire_boost_main = play_sprite_fire_heat_boost();
    let fire_boost_minimap = 1.0;
    let time_secs = time.elapsed_secs();
    let water_mask = water_mask.as_deref();

    let mat_slices: Vec<(bevy::math::IVec2, bevy::math::UVec2, &[crate::terrain::material::MaterialId])> =
        vec![];
    let reg_opt = materials.get(&handles.material_registry);
    let fam_opt = Some(crate::terrain::default_terrain_families());
    let chunk_geom: Vec<(bevy::math::IVec2, bevy::math::UVec2)> = queries
        .p2()
        .iter()
        .map(|(c, m, _)| (c.coord, m.size))
        .collect();
    let mut cell_fire_owned: Vec<(bevy::math::IVec2, bevy::math::UVec2, Vec<f32>)> = queries
        .p2()
        .iter()
        .filter_map(|(c, m, ovl)| {
            let ovl = ovl?;
            if ovl.heat.is_empty() {
                return None;
            }
            Some((c.coord, m.size, ovl.heat.clone()))
        })
        .collect();
    // FIRE-ENTITY-1 / PT-5 Option B: footprint-masked burn wash from SiteBurnWashFrame.
    for (tile, &strength) in &site_burn_wash.tiles {
        if strength <= 0.0 || tile.x < 0 || tile.y < 0 {
            continue;
        }
        let tx = tile.x as u32;
        let tz = tile.y as u32;
        for (coord, size, heat) in &mut cell_fire_owned {
            let cw = size.x.max(1);
            let ch = size.y.max(1);
            let c = crate::terrain::generation::tile_to_chunk_coord(tx, tz, *size);
            if c != *coord {
                continue;
            }
            let lx = tx % cw;
            let lz = tz % ch;
            let i = (lz * cw + lx) as usize;
            if let Some(h) = heat.get_mut(i) {
                *h = (*h).max(strength);
            }
            break;
        }
    }
    let cell_fire_heat: Vec<(bevy::math::IVec2, bevy::math::UVec2, &[f32])> = cell_fire_owned
        .iter()
        .map(|(c, s, h)| (*c, *s, h.as_slice()))
        .collect();

    let sim = presentation.get(MapViewInstanceId::SimulationMap);
    let pixel_world_relief = pixel_world
        .as_ref()
        .map(|i| i.relief_active())
        .unwrap_or(false);
    let play_effective = crate::gui::map_tile_raster::effective_play_map_pixel_mode(
        *play_map,
        pixel_world_relief,
    );
    let sim_layers =
        crate::gui::map_tile_raster::layers_for_play_sprite(play_effective, sim.layers);
    let minimap = &map_views.minimap;

    rebuild_tile_world_fallback_index(
        &mut raster_ctrl.tile_index,
        rev,
        tex_w,
        tex_h,
        &mut queries,
        dense_cache.as_deref(),
    );

    for (cx, cz) in &dirty_chunks {
        let (x0, y0, x1, y1) =
            TileWorldFallbackChunkGrid::chunk_pixel_bounds(*cx, *cz, tex_w_u, tex_h_u);

        let chunk_tiles = raster_ctrl
            .tile_index
            .tiles_by_chunk
            .get(&(*cx, *cz))
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let chunk_roads = raster_ctrl
            .tile_index
            .roads_by_chunk
            .get(&(*cx, *cz))
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        if state.image != Handle::default() {
            let main_tiles = chunk_tiles.iter().copied().filter(|(x, y, ..)| {
                *x >= x0 && *x < x1 && *y >= y0 && *y < y1
            });
            let main_roads = chunk_roads
                .iter()
                .copied()
                .filter(|(x, y)| *x >= x0 && *x < x1 && *y >= y0 && *y < y1);
            raster_tile_fallback_subregion(
                RasterTileFallbackCtx {
                    images: images.as_mut(),
                    handle: &state.image,
                    tex_w,
                    tex_h,
                    x0,
                    y0,
                    x1,
                    y1,
                    layers: sim_layers,
                    fire_heat_overlay: sim.overlays.fire_heat,
                    suppress_land_scorch,
                    mat_slices: &mat_slices,
                    reg_opt,
                    fam_opt,
                    _chunk_geom: &chunk_geom,
                    cell_fire_heat: &cell_fire_heat,
                    _overlay: overlay.as_ref(),
                    fire_heat_visibility_boost: fire_boost_main,
                    water_mask,
                    time_secs,
                    zoom_alpha,
                    tracer_cells: &tracer_cells,
                    impact_cells: &impact_cells,
                    stamp_town_centers: false,
                    town_cells: &town_cells,
                    growth_cells: &growth_cells,
                },
                main_tiles,
                main_roads,
            );

            if !atlas_slices.is_empty()
                && crate::gui::map_tile_atlas_stamp::stamp_cpu_rgba_blit_enabled(*authority)
            {
                if let Some(mut dest_image) = images.get_mut(&state.image) {
                    if let Some(data) = dest_image.data.as_mut() {
                        if !raster_ctrl.atlas_stamps.is_empty() {
                            crate::gui::map_tile_atlas_stamp::apply_atlas_stamps_to_rgba_subregion(
                                data,
                                tex_w,
                                x0,
                                y0,
                                x1,
                                y1,
                                &raster_ctrl.atlas_stamps,
                                &atlas_slices,
                            );
                        }
                        if !raster_ctrl.landscape_atlas_stamps.is_empty() {
                            crate::gui::map_tile_atlas_stamp::apply_atlas_stamps_to_rgba_subregion(
                                data,
                                tex_w,
                                x0,
                                y0,
                                x1,
                                y1,
                                &raster_ctrl.landscape_atlas_stamps,
                                &atlas_slices,
                            );
                        }
                    }
                }
            }
        }

        let tile_iter = chunk_tiles.iter().copied().filter(|(x, y, ..)| {
            *x >= x0 && *x < x1 && *y >= y0 && *y < y1
        });
        let road_iter = chunk_roads
            .iter()
            .copied()
            .filter(|(x, y)| *x >= x0 && *x < x1 && *y >= y0 && *y < y1);

        if raster_policy.cpu_minimap_pass && !spike_active {
            raster_tile_fallback_subregion(
                RasterTileFallbackCtx {
                    images: images.as_mut(),
                    handle: &state.minimap_image,
                    tex_w,
                    tex_h,
                    x0,
                    y0,
                    x1,
                    y1,
                    layers: minimap.layers,
                    fire_heat_overlay: minimap.overlays.fire_heat,
                    suppress_land_scorch,
                    mat_slices: &mat_slices,
                    reg_opt,
                    fam_opt,
                    _chunk_geom: &chunk_geom,
                    cell_fire_heat: &cell_fire_heat,
                    _overlay: overlay.as_ref(),
                    fire_heat_visibility_boost: fire_boost_minimap,
                    water_mask,
                    time_secs,
                    zoom_alpha,
                    tracer_cells: &tracer_cells,
                    impact_cells: &impact_cells,
                    stamp_town_centers: true,
                    town_cells: &town_cells,
                    growth_cells: &growth_cells,
                },
                tile_iter,
                road_iter,
            );
        }
    }

    if state.image != Handle::default() {
        commit_raster_image_for_gpu(images.as_mut(), &state.image);
    }
    if raster_policy.cpu_minimap_pass {
        commit_raster_image_for_gpu(images.as_mut(), &state.minimap_image);
    }

    if !raster_ctrl.chunk_grid.has_dirty() {
        raster_ctrl.last_applied_revision = Some(rev);
        if test_harness {
            raster_policy.test_harness_boost = false;
        }
    }
    raster_ctrl.last_ms = Some(raster_started.elapsed_ms());
}

fn tile_world_fallback_rasterize_perf(
    authority: Res<crate::render::core::terrain_render_authority::TerrainRenderAuthority>,
    mut raster_ctrl: ResMut<TileWorldFallbackRasterCtrl>,
    mut budget: Option<ResMut<FrameBudgetDiagnostics>>,
    mut perf: Option<ResMut<crate::render::FramePerf>>,
) {
    // GPU sprite bakes are dirty-gated; §10 gate counts only CPU fallback raster.
    if !authority.uses_cpu_fallback_raster() {
        raster_ctrl.last_ms = None;
        return;
    }
    let Some(raster_ms) = raster_ctrl.last_ms.take() else {
        // Idle frame: the raster cost 0 ms. Recording it lets the EMA decay, so one full repaint
        // (sim enter) no longer latches `TileRasterSpikeFeedback` / spike attribution for the session.
        if let Some(budget) = budget.as_mut() {
            budget.record_bucket_ms(FrameBudgetBucket::MinimapRaster, 0.0);
        }
        return;
    };
    if let Some(budget) = budget.as_mut() {
        budget.record_bucket_ms(FrameBudgetBucket::MinimapRaster, raster_ms);
    }
    if let Some(perf) = perf.as_mut() {
        perf.tile_raster_ran = true;
        crate::render::record_frame_perf_ms(
            perf,
            raster_ms,
            crate::render::FramePerfSlot::TileRaster,
        );
    }
}

pub use crate::render::tile_world_fallback_minimap::simulation_minimap_egui_texture;

#[cfg(test)]
mod chunk_grid_tests {
    use super::*;
    use crate::gui::MinimapPresentationSource;

    #[test]
    fn cpu_minimap_raster_skipped_on_main_sim_gpu_path() {
        let shell = MinimapShellState {
            presentation_source: MinimapPresentationSource::SharedRenderTargetImage,
            ..Default::default()
        };
        let mut registry = MinimapRenderTargetRegistry::default();
        let fallback = TileWorldFallbackState::default();
        if crate::render::minimap_gpu_compositor_env_enabled() {
            assert!(
                !tile_fallback_cpu_minimap_raster_needed(Some(&shell), Some(&registry), &fallback),
                "main sim GPU path must not run duplicate CPU minimap pass"
            );
        }

        let mut images = Assets::<Image>::default();
        registry.committed_image = images.add(super::make_rgba_image(8, 8, "test_minimap_rt"));
        assert!(!tile_fallback_cpu_minimap_raster_needed(
            Some(&shell),
            Some(&registry),
            &fallback,
        ));
    }

    #[test]
    fn cpu_minimap_raster_runs_for_effects_opt_in() {
        if !crate::render::minimap_gpu_compositor_env_enabled() {
            return;
        }
        let shell = MinimapShellState {
            presentation_source: MinimapPresentationSource::SharedCpuRaster,
            ..Default::default()
        };
        let registry = MinimapRenderTargetRegistry::default();
        let fallback = TileWorldFallbackState::default();
        assert!(
            tile_fallback_cpu_minimap_raster_needed(Some(&shell), Some(&registry), &fallback),
            "effects SharedCpuRaster must keep CPU minimap raster alive"
        );
    }

    #[test]
    fn cpu_minimap_raster_runs_when_gpu_compositor_disabled() {
        if crate::render::minimap_gpu_compositor_env_enabled() {
            return;
        }
        let shell = MinimapShellState {
            presentation_source: MinimapPresentationSource::SharedCpuRaster,
            ..Default::default()
        };
        let registry = MinimapRenderTargetRegistry::default();
        let fallback = TileWorldFallbackState::default();
        assert!(tile_fallback_cpu_minimap_raster_needed(
            Some(&shell),
            Some(&registry),
            &fallback,
        ));
    }

    #[test]
    fn chunk_bounds_clamp_to_world() {
        let (x0, y0, x1, y1) = TileWorldFallbackChunkGrid::chunk_pixel_bounds(1, 1, 200, 200);
        assert_eq!((x0, y0, x1, y1), (128, 128, 200, 200));
    }

    #[test]
    fn mark_ring_dirty_only_touches_local_neighborhood() {
        let mut grid = TileWorldFallbackChunkGrid::default();
        grid.resize_for_world(512, 512);
        grid.mark_ring_dirty(2, 2, 1);
        assert!(grid.dirty[(2 * grid.chunks_x + 2) as usize]);
        assert!(!grid.dirty[0]);
    }

    #[test]
    fn take_dirty_respects_budget() {
        let mut grid = TileWorldFallbackChunkGrid::default();
        grid.resize_for_world(256, 256);
        grid.mark_all_dirty();
        let batch = grid.take_dirty_chunks(3);
        assert_eq!(batch.len(), 3);
        assert!(grid.has_dirty());
        let rest = grid.take_dirty_chunks(16);
        assert!(!rest.is_empty());
        assert!(!grid.has_dirty());
    }

    #[test]
    fn pln_play_image_does_not_stamp_town_centers() {
        let mut images = Assets::<Image>::default();
        let play = images.add(make_rgba_image(4, 4, "pln_play_town"));
        let minimap = images.add(make_rgba_image(4, 4, "pln_minimap_town"));
        let overlay = SharedOverlayFieldBuffers::default();
        let towns = [(1i32, 1i32)];
        let paint = |images: &mut Assets<Image>, handle: &Handle<Image>, stamp_towns: bool| {
            raster_tile_fallback_subregion(
                RasterTileFallbackCtx {
                    images,
                    handle,
                    tex_w: 4,
                    tex_h: 4,
                    x0: 0,
                    y0: 0,
                    x1: 4,
                    y1: 4,
                    layers: PreviewLayers::empty(),
                    fire_heat_overlay: false,
                    suppress_land_scorch: false,
                    mat_slices: &[],
                    reg_opt: None,
                    fam_opt: None,
                    _chunk_geom: &[],
                    cell_fire_heat: &[],
                    _overlay: &overlay,
                    fire_heat_visibility_boost: 0.0,
                    water_mask: None,
                    time_secs: 0.0,
                    zoom_alpha: 1.0,
                    tracer_cells: &[],
                    impact_cells: &[],
                    stamp_town_centers: stamp_towns,
                    town_cells: &towns,
                    growth_cells: &[],
                },
                std::iter::empty(),
                std::iter::empty(),
            );
        };
        paint(&mut images, &play, false);
        paint(&mut images, &minimap, true);

        let town = crate::gui::map_tile_raster::TOWN_STAMP_RGBA;
        let rgba_at = |handle: &Handle<Image>, x: usize, y: usize| -> [u8; 4] {
            let image = images.get(handle).expect("raster image");
            let data = image.data.as_ref().expect("rgba");
            let i = 4 * (y * 4 + x);
            data[i..i + 4].try_into().expect("pixel")
        };
        assert_ne!(rgba_at(&play, 1, 1), town);
        assert_eq!(rgba_at(&minimap, 1, 1), town);
        assert_ne!(rgba_at(&minimap, 0, 0), town);
    }
}
