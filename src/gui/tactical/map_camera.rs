//! Pan / zoom / edge-scroll / rotate for [`MainWorldCamera`] (RTT path).
//!
//! **Pan:** right-mouse drag (primary), middle-mouse / Space grip (legacy), **WASD** (default
//! binds) **and arrow keys** (fixed RTS aliases), edge-scroll.
//!
//! **RPC-2-002…004:** ApplyInput + wheel + startup/focus commit [`ViewProjectionAuthority`] first
//! (`MapCameraInput`). [`apply_derived_map_camera_desired`] /
//! [`derive_map_camera_desired_from_view_authority`] is the sole [`MapCameraDesired`] writer
//! (component + [`MapCameraDesiredRes`] — compatibility mirror only). Schedule:
//! **ApplyInput → DeriveDesired → Smooth**.

use bevy::ecs::system::SystemParam;
use bevy::input::mouse::{AccumulatedMouseScroll, MouseWheel};
use crate::gui::DeprecatedInteraction;
use bevy::diagnostic::FrameCount;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::engine::states::BaseState;
use crate::engine::{ActiveTestScene, TestScene};
use crate::render::view_runtime::ViewProjectionAuthority;
use crate::gui::ActiveMapViewInput;
use crate::gui::in_game_hud::SimulationMapViewportFill;
use crate::gui::tactical::sim_map_rtt::{apply_simulation_map_camera_clear, simulation_map_texture_extent};
use crate::gui::SimulationMapTexture;
use crate::gui::style::UiPalette;
use crate::gui::{InputBindings, InputFrame, SimulationMapViewport, SimulationViewportSyncSet};
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::gui::representation_governance::ScaffoldContract;
use crate::render::{trace_camera_sync, DebugRenderTraceConfig};

/// Hybrid orthographic tilt tuning (VA5 scaffold — visual-only).
#[allow(dead_code)]
pub const HYBRID_ORTO_CAMERA_SCAFFOLD: ScaffoldContract = ScaffoldContract {
    owner: "gui/map_camera",
    intended_replacement: "documented camera runbook final strategic-zoom mode",
    exit_condition: "ortho curve matches experience_layer zoom spec under FULL_APP",
    removal_trigger: "duplicate projection writers for WorldMain",
};

/// [`crate::gui::ViewAuthoritySystemSet::SyncViewManager`] is ordered **after** this set so
/// DeriveDesired mirrors authority → [`MapCameraDesired`] before the view-manager bridge.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum MapCameraSystemSet {
    ApplyInput,
    Smooth,
    DeriveDesired,
}

/// Marker on the root [`Camera2d`] that renders the tactical map RTT.
#[derive(Component)]
pub struct MainWorldCamera;

/// Last orthographic fit written by [`sync_main_world_camera_projection`] (debug).
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct MainWorldCameraOrthoTrace {
    pub fixed_width: f32,
    pub fixed_height: f32,
    pub view_pixels: Vec2,
    pub authority_zoom: f32,
    pub desired_zoom: f32,
    /// XY center committed to [`MainWorldCamera`] this frame (matches RTT ortho).
    pub camera_center: Vec2,
}

/// Per-frame zoom audit — enable `RUST_LOG=map_camera_zoom=debug` (warn on reverts).
#[derive(Resource, Clone, Debug, Default)]
pub struct MapCameraZoomAudit {
    pub frame: u32,
    pub authority_zoom: f32,
    pub desired_zoom: f32,
    pub ortho_fixed_w: f32,
    pub ortho_fixed_h: f32,
    pub view_px: Vec2,
}

/// Called from [`ViewProjectionAuthority::commit_pose`] for WorldMain (every pose writer).
pub fn on_world_main_pose_committed(
    writer: crate::render::view_runtime::ViewAuthorityWriter,
    prev_zoom: Option<f32>,
    new_zoom: f32,
) {
    use crate::render::view_runtime::ViewAuthorityWriter;
    let writer_name = match writer {
        ViewAuthorityWriter::MapCameraInput => "MapCameraInput",
        ViewAuthorityWriter::BridgeCompat => "BridgeCompat",
        ViewAuthorityWriter::ViewportPipeline => "ViewportPipeline",
        ViewAuthorityWriter::MinimapFollow => "MinimapFollow",
        ViewAuthorityWriter::MinimapShell => "MinimapShell",
        ViewAuthorityWriter::PreviewPanel => "PreviewPanel",
        ViewAuthorityWriter::Unset => "Unset",
    };
    if let Some(prev) = prev_zoom {
        let ratio = if prev > 1e-6 { new_zoom / prev } else { 1.0 };
        if ratio < 0.65 && (prev - new_zoom).abs() > 0.05 {
            bevy::log::warn!(
                target: "map_camera_zoom",
                "ZOOM_REVERT writer={writer_name} {prev:.4} -> {new_zoom:.4} (ratio={ratio:.3})"
            );
        }
    }
    bevy::log::debug!(
        target: "map_camera_zoom",
        "POSE_COMMIT writer={writer_name} zoom={new_zoom:.4}"
    );
}

/// Compatibility pose mirror on [`MainWorldCamera`] — **not** pose authority.
///
/// Sole production writer: [`derive_map_camera_desired_from_view_authority`] (via
/// [`apply_derived_map_camera_desired`]). Truth = [`ViewProjectionAuthority`]; presentation
/// (Smooth / ortho) reads this mirror. [`Res<MapCameraDesiredRes>`] tracks the same value.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct MapCameraDesired {
    pub translation: Vec3,
    pub scale: Vec3,
    pub rotation: Quat,
}

impl Default for MapCameraDesired {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            scale: Vec3::ONE,
            rotation: Quat::IDENTITY,
        }
    }
}

#[derive(Default)]
struct MapCameraInputLocals {
    middle_tap: Option<f32>,
    before_apply: Option<MapCameraDesired>,
}

/// RTS-style map camera mode (diagnostic label; future behavior hooks).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MapCameraMode {
    /// Default free pan / zoom.
    #[default]
    Strategic,
    /// Tighter framing semantics (reserved for unit snap, etc.).
    Tactical,
    /// Scripted or smoothed paths (reserved).
    Cinematic,
}

impl MapCameraMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Strategic => "STRAT",
            Self::Tactical => "TACT",
            Self::Cinematic => "CINE",
        }
    }

    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Strategic => Self::Tactical,
            Self::Tactical => Self::Cinematic,
            Self::Cinematic => Self::Strategic,
        }
    }
}

/// RTS camera toggles (`base_visual_dev01` theme 1).
#[derive(Resource, Clone, Debug)]
pub struct MapCameraSettings {
    pub edge_scroll_enabled: bool,
    pub mode: MapCameraMode,
}

impl Default for MapCameraSettings {
    fn default() -> Self {
        Self {
            edge_scroll_enabled: true,
            mode: MapCameraMode::default(),
        }
    }
}

/// Resource twin of the [`MapCameraDesired`] component (Bevy 0.19: no dual Component+Resource derive).
///
/// Compatibility mirror only — written solely by [`apply_derived_map_camera_desired`].
#[derive(Resource, Clone, Debug, PartialEq, Default)]
pub struct MapCameraDesiredRes(pub MapCameraDesired);

impl std::ops::Deref for MapCameraDesiredRes {
    type Target = MapCameraDesired;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for MapCameraDesiredRes {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

pub struct MapCameraPlugin;

impl Plugin for MapCameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MapCameraDesiredRes>()
            .init_resource::<MapCameraSettings>()
            .add_plugins(crate::gui::InputFramePlugin)
            .configure_sets(
                Update,
                (
                    MapCameraSystemSet::DeriveDesired.after(MapCameraSystemSet::ApplyInput),
                    MapCameraSystemSet::Smooth.after(MapCameraSystemSet::DeriveDesired),
                ),
            )
            .add_systems(
                Update,
                derive_map_camera_desired_from_view_authority
                    .in_set(MapCameraSystemSet::DeriveDesired)
                    .run_if(in_simulation_or_editor_map),
            )
            .add_systems(
                Update,
                (
                    map_camera_apply_input,
                    map_camera_wheel_zoom_system.after(map_camera_apply_input),
                )
                    .chain()
                    .in_set(MapCameraSystemSet::ApplyInput)
                    .run_if(in_simulation_or_editor_map),
            )
            .init_resource::<MainWorldCameraOrthoTrace>()
            .init_resource::<MapCameraZoomAudit>()
            .add_systems(
                Update,
                (
                    map_camera_smooth_toward_desired.in_set(MapCameraSystemSet::Smooth),
                    apply_main_world_camera_ortho_immediate.after(MapCameraSystemSet::Smooth),
                )
                    .chain()
                    .run_if(in_simulation_or_editor_map),
            )
            .add_systems(
                PostUpdate,
                (
                    sync_main_world_camera_projection,
                    map_camera_zoom_audit_system.after(sync_main_world_camera_projection),
                )
                    .chain()
                    .in_set(SimulationViewportSyncSet::ApplyCameraProjection)
                    .run_if(in_simulation_or_editor_map),
            );
    }
}

pub fn in_simulation_or_editor_map(state: Res<State<BaseState>>) -> bool {
    matches!(
        state.get(),
        BaseState::Simulation | BaseState::Editor
    )
}

const EDGE_FRACTION: f32 = 0.06;
const KEY_PAN: f32 = 520.0;
const EDGE_PAN: f32 = 340.0;
const GRIP_PAN: f32 = 620.0;
/// Per-notch scale multiplier — soft enough for continuous mouse-wheel feel.
/// Was 1.20 (too jumpy); ~6–7% per normalized notch.
const ZOOM_FACTOR: f32 = 1.065;
/// Z-plane for [`MainWorldCamera`] and map pose lift (weather/VFX children share this stack).
pub const MAIN_WORLD_CAMERA_Z: f32 = 999.0;
/// Fallback zoom limits when viewport/world size is unknown (witness / alpha only).
pub const MAP_ZOOM_CLAMP: (f32, f32) = (0.35, 10000.0);

#[inline]
fn sanitize_map_zoom_input(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

/// RTT path — ortho aspect follows fill rect matched to GPU texture aspect (no letterbox ghost).
#[must_use]
pub fn map_camera_rtt_view_pixels(fill: &SimulationMapViewport, tex_extent: Vec2) -> Vec2 {
    if !fill.is_adequate_for_camera() {
        return tex_extent.max(Vec2::splat(1.0));
    }
    let logical = fill.logical_size();
    let tex = tex_extent.max(Vec2::splat(1.0));
    let aspect = (tex.x / tex.y).max(1e-6);
    let logical_aspect = logical.x / logical.y.max(1.0);
    if (logical_aspect - aspect).abs() < 1e-4 {
        logical
    } else if logical_aspect > aspect {
        Vec2::new(logical.y * aspect, logical.y)
    } else {
        Vec2::new(logical.x, logical.x / aspect)
    }
}

/// Legacy alias — tactical map uses RTT fill rect, not full-window render.
#[inline]
#[must_use]
pub fn tactical_map_full_window_render() -> bool {
    false
}

#[must_use]
pub fn map_camera_viewport_pixels(
    _window: Vec2,
    map_viewport: Option<&SimulationMapViewport>,
) -> Vec2 {
    map_viewport
        .filter(|v| v.is_adequate_for_camera())
        .map(|v| v.logical_size())
        .unwrap_or(Vec2::splat(1.0))
}

/// World-space half-extents visible at the map center — matches [`orthographic_fixed_world_span`].
#[must_use]
pub fn map_visible_half_extents(scale: f32, viewport: Vec2, world: Vec2) -> Vec2 {
    let (fw, fh) = orthographic_fixed_world_span(viewport, scale.max(1e-4), world.x, world.y);
    Vec2::new(fw * 0.5, fh * 0.5)
}

/// World span for orthographic [`ScalingMode::Fixed`] — matches viewport aspect (no letterbox stretch).
#[must_use]
pub fn orthographic_fixed_world_span(view_px: Vec2, zoom: f32, _world_w: f32, _world_h: f32) -> (f32, f32) {
    let z = zoom.max(1e-4);
    (view_px.x / z, view_px.y / z)
}

/// Zoom limits derived from world size and window so large maps can zoom in further and small maps can zoom out.
#[must_use]
pub fn map_zoom_limits_for_world(world_w: f32, world_h: f32, viewport: Vec2) -> (f32, f32) {
    let w = world_w.max(1.0);
    let h = world_h.max(1.0);
    let vp = Vec2::new(viewport.x.max(1.0), viewport.y.max(1.0));
    let fit = (vp.x / w).min(vp.y / h) * 0.92;
    // Allow deep strategic zoom-out (~2% of fit-to-world zoom) for full operational context.
    let lo = (fit * 0.02).max(0.02);
    // Allow zoom until ~8 tiles span the shorter viewport edge (tile inspection on 4k+ worlds).
    let min_span_tiles = 8.0_f32;
    let hi_from_tile_span = vp.x.min(vp.y) / min_span_tiles;
    let hi = hi_from_tile_span.max(fit * 14.0).max(8.0).min(1000000.0);
    (lo, hi)
}

/// Keep some map on screen, but allow centering any world point including edges
/// (up to half a view of void beyond the edge — not the old “edges glued to screen”).
#[must_use]
pub fn clamp_map_camera_translation_xy(
    center: Vec2,
    scale: f32,
    world: Vec2,
    viewport: Vec2,
) -> Vec2 {
    let half = map_visible_half_extents(scale, viewport, world);
    // Edge-center: camera may sit on world origin / far corner.
    // Soft void limit: don't slide so far that less than ~12% of the view still covers the map.
    let void_slack = half * 0.88;
    let min = Vec2::ZERO - void_slack;
    let max = world + void_slack;
    let x = if min.x > max.x {
        world.x * 0.5
    } else {
        center.x.clamp(min.x, max.x)
    };
    let y = if min.y > max.y {
        world.y * 0.5
    } else {
        center.y.clamp(min.y, max.y)
    };
    Vec2::new(x, y)
}
const ROTATE_STEP: f32 = 1.35_f32.to_radians();
const SMOOTH_LAMBDA: f32 = 12.0;
/// MAP-ZOOM-001 / Option A — relative scale change above this snaps pan (ortho already instant).
pub const MAP_ZOOM_AXIS_SNAP_EPS: f32 = 0.002;
/// Pan/rotation already matched — skip lerp + clamp work.
const MAP_CAMERA_AT_REST_EPS: f32 = 0.05;
/// Cap smoothing dt so multi-second frame spikes do not overshoot pan/zoom lerp.
const MAX_CAMERA_SMOOTH_DT_SECS: f32 = 0.05;

/// Normalized zoom in `[0, 1]` from [`MAP_ZOOM_CLAMP`] using logical map scale `scale.x`.
#[inline]
pub fn map_zoom_alpha(scale_x: f32) -> f32 {
    map_zoom_alpha_with_limits(scale_x, MAP_ZOOM_CLAMP.0, MAP_ZOOM_CLAMP.1)
}

/// Target zoom alpha for P2-VFX-VISUAL-001 tactical witness (`stage5_full_app_harness`).
pub const TACTICAL_VFX_PROOF_ZOOM_ALPHA: f32 =
    crate::terrain::world_scale_contract::TACTICAL_PROOF_ZOOM_ALPHA;

/// Inverse of [`map_zoom_alpha_with_limits`] — pick map scale for a normalized zoom band.
#[inline]
#[must_use]
pub fn map_scale_for_zoom_alpha(alpha: f32, zoom_lo: f32, zoom_hi: f32) -> f32 {
    let span = (zoom_hi - zoom_lo).max(1e-5);
    zoom_lo + alpha.clamp(0.0, 1.0) * span
}

/// Normalized zoom using per-world limits from [`map_zoom_limits_for_world`].
#[inline]
#[must_use]
pub fn map_zoom_alpha_with_limits(scale_x: f32, zoom_lo: f32, zoom_hi: f32) -> f32 {
    let span = (zoom_hi - zoom_lo).max(1e-5);
    let z = scale_x.clamp(zoom_lo, zoom_hi);
    ((z - zoom_lo) / span).clamp(0.0, 1.0)
}

/// Pan/zoom the tactical camera to frame a world-space tile AABB (fire test / intel focus).
#[must_use]
pub fn map_camera_desired_fit_tile_aabb(
    min_tile: Vec2,
    max_tile: Vec2,
    map_vp: &SimulationMapViewport,
    window_px: Vec2,
    tex_extent: Vec2,
    world_w: f32,
    world_h: f32,
    margin: f32,
) -> MapCameraDesired {
    let center = (min_tile + max_tile) * 0.5;
    let span = (max_tile - min_tile).max(Vec2::splat(32.0));
    let viewport = map_camera_viewport_pixels(window_px, Some(map_vp));
    let view_px = map_camera_rtt_view_pixels(map_vp, tex_extent);
    let (zoom_lo, zoom_hi) = map_zoom_limits_for_world(world_w, world_h, viewport);
    let m = margin.max(1.05);
    let zoom = (view_px.x / (span.x * m))
        .min(view_px.y / (span.y * m))
        .clamp(zoom_lo, zoom_hi);
    MapCameraDesired {
        translation: Vec3::new(center.x, center.y, MAIN_WORLD_CAMERA_Z),
        scale: Vec3::splat(zoom),
        ..Default::default()
    }
}

#[inline]
fn test_scene_zoom(test_scene: Option<Res<ActiveTestScene>>) -> f32 {
    test_scene
        .as_ref()
        .map(|ts| match ts.0 {
            TestScene::Weather => 1.25,
            TestScene::Fire | TestScene::Vfx => 1.95,
            TestScene::Atmosphere
            | TestScene::SubFx
            | TestScene::PlayQuad
            | TestScene::DamFlood
            | TestScene::WaterLab
            | TestScene::RoadLab
            | TestScene::BigMap
            | TestScene::HugeMap => {
                1.75
            }
            TestScene::Visual | TestScene::VfxSandbox => 2.1,
            TestScene::City | TestScene::BuildReadability => 2.1,
            // 64² plot: close enough to read storeys and the row of copies.
            TestScene::StudioPlot => 3.0,
            TestScene::None => 1.0,
        })
        .unwrap_or(1.0)
}

/// Match [`crate::render::tile_world_fallback::focus_main_camera_on_world_params`] default orthographic scale.
pub fn default_map_zoom_for_world(test_scene: Option<Res<ActiveTestScene>>) -> f32 {
    test_scene_zoom(test_scene)
}

fn map_fill_accepts_pointer(interaction: &DeprecatedInteraction) -> bool {
    matches!(*interaction, DeprecatedInteraction::Hovered | DeprecatedInteraction::Pressed)
}

/// Working pose for ApplyInput: authority first; Transform seed if WorldMain unset (pre-focus).
fn map_camera_pose_seed_from_authority(
    authority: &ViewProjectionAuthority,
    tf: &Transform,
) -> MapCameraDesired {
    use crate::render::view_runtime::ViewSurfaceId;
    if authority.surface(ViewSurfaceId::WorldMain).is_some() {
        return crate::gui::view_authority::map_camera_desired_from_view_authority(authority);
    }
    MapCameraDesired {
        translation: Vec3::new(tf.translation.x, tf.translation.y, MAIN_WORLD_CAMERA_Z),
        scale: Vec3::splat(default_map_zoom_for_world(None)),
        rotation: tf.rotation,
    }
}

/// Keyboard / mouse / window input for map camera (one domain).
#[derive(SystemParam)]
struct MapCamInputDevices<'w, 's> {
    time: Res<'w, Time>,
    bindings: Res<'w, InputBindings>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    mouse_btn: Res<'w, ButtonInput<MouseButton>>,
    input_frame: Res<'w, InputFrame>,
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
}

/// Viewport / RTT / world size surface the camera reads.
#[derive(SystemParam)]
struct MapCamViewportSurface<'w, 's> {
    fill: Res<'w, SimulationMapViewport>,
    tex: Res<'w, SimulationMapTexture>,
    images: Res<'w, Assets<Image>>,
    map_fill_interaction: Query<'w, 's, &'static DeprecatedInteraction, With<SimulationMapViewportFill>>,
    params: Res<'w, WorldGenParams>,
}

/// Camera pose writers + apply-input locals.
#[derive(SystemParam)]
struct MapCamWrite<'w, 's> {
    settings: ResMut<'w, MapCameraSettings>,
    authority: ResMut<'w, ViewProjectionAuthority>,
    q_cam: Query<'w, 's, &'static mut Transform, With<MainWorldCamera>>,
    locals: Local<'s, MapCameraInputLocals>,
}

/// Presentation path (active map surface / pixel-world / input routing).
#[derive(SystemParam)]
struct MapCamPresentationPath<'w> {
    active_map_surface: Res<'w, ActiveMapViewInput>,
    world_mode: Option<Res<'w, crate::gui::WorldPresentationMode>>,
    pixel_rig: Option<Res<'w, crate::render::pixel_world::PixelWorldCameraRig>>,
    input_routing: Option<Res<'w, crate::render::view_runtime::ViewInputRoutingState>>,
}

fn map_camera_apply_input(
    devices: MapCamInputDevices,
    viewport: MapCamViewportSurface,
    write: MapCamWrite,
    path: MapCamPresentationPath,
) {
    let MapCamInputDevices {
        time,
        bindings,
        keys,
        mouse_btn,
        input_frame,
        windows,
    } = devices;
    let MapCamViewportSurface {
        fill,
        tex,
        images,
        map_fill_interaction,
        params,
    } = viewport;
    let MapCamWrite {
        mut settings,
        mut authority,
        mut q_cam,
        mut locals,
    } = write;
    let MapCamPresentationPath {
        active_map_surface,
        world_mode,
        pixel_rig,
        input_routing,
    } = path;

    // PERF-INSTR-VFX-001: name this system inside the `map_cam` wall bracket (STALL/PERF only).
    let _perf = crate::render::PerfScope::new("upd_map_camera_apply_input");
    locals.before_apply = None;

    let Ok(mut tf) = q_cam.single_mut() else {
        return;
    };

    let tex_extent = simulation_map_texture_extent(tex.as_ref(), images.as_ref());
    let viewport = map_camera_rtt_view_pixels(fill.as_ref(), tex_extent);
    let pointer_on_map = map_fill_interaction
        .single()
        .map(map_fill_accepts_pointer)
        .unwrap_or(false);
    // CQ-05: UI chrome / play panels block **pointer** camera only (mouse pan, edge scroll).
    // Keyboard pan / recenter / zoom-reset stay available while the cursor is over HUD.
    let pointer_blocks_mouse = !pointer_on_map
        || input_routing.is_some_and(|r| r.world_pointer_input_disabled());

    let mut pose = map_camera_pose_seed_from_authority(authority.as_ref(), tf.as_ref());
    locals.before_apply = Some(pose.clone());

    if active_map_surface
        .0
        .is_some_and(|id| id == crate::gui::MapViewInstanceId::Minimap)
    {
        let grip = keys.pressed(bindings.map_mouse_grip)
            || mouse_btn.pressed(MouseButton::Middle)
            || mouse_btn.pressed(MouseButton::Right);
        if grip {
            return;
        }
        if input_frame.scroll_delta.abs() >= f32::EPSILON {
            return;
        }
    }

    if active_map_surface.blocks_main_world_map_camera_input() {
        return;
    }

    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    if keys.just_pressed(bindings.map_toggle_edge_scroll) {
        settings.edge_scroll_enabled = !settings.edge_scroll_enabled;
    }

    if keys.just_pressed(bindings.map_cycle_camera_mode) {
        settings.mode = settings.mode.next();
    }

    let world_w = params.width as f32;
    let world_h = params.height as f32;
    let world = Vec2::new(world_w, world_h);
    let center_xy = if params.width > 0 && params.height > 0 {
        Vec3::new(world_w * 0.5, world_h * 0.5, 0.0)
    } else {
        pose.translation
    };

    if keys.just_pressed(bindings.map_recenter_world) {
        pose.translation = center_xy;
    }
    if mouse_btn.just_pressed(MouseButton::Middle) {
        let now = time.elapsed_secs();
        if let Some(prev) = locals.middle_tap {
            if now - prev < 0.45 {
                pose.translation = center_xy;
                locals.middle_tap = None;
            } else {
                locals.middle_tap = Some(now);
            }
        } else {
            locals.middle_tap = Some(now);
        }
    }

    let default_z = default_map_zoom_for_world(None);
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    if keys.just_pressed(bindings.map_reset_zoom) && !ctrl {
        pose.scale = Vec3::splat(default_z);
    }

    if keys.just_pressed(bindings.map_frame_world) {
        pose.translation = center_xy;
        let margin = 0.9;
        let s = margin * (viewport.x / world_w.max(1.0)).min(viewport.y / world_h.max(1.0));
        pose.scale = Vec3::splat(sanitize_map_zoom_input(s));
    }

    // Voxel view: screen right / up turn with the camera's quarter-turn yaw; zoom has its own range.
    let pixel_world = world_mode.as_deref().is_some_and(|m| m.is_pixel_world());
    let (axis_right, axis_up) = if pixel_world {
        crate::render::pixel_world::pixel_world_pan_axes(
            pixel_rig.as_deref().copied().unwrap_or_default().yaw_radians(),
        )
    } else {
        (Vec2::X, Vec2::Y)
    };
    let screen_to_world = |v: Vec2| axis_right * v.x + axis_up * v.y;

    let fast = keys.pressed(bindings.map_pan_fast_modifier);
    // Zoom-scaled pan: zoomed-in (high scale) → slower world travel; zoomed-out → faster.
    // Screen-feel stays closer to constant — not a fixed world-unit step.
    let zoom = pose.scale.x.max(0.05);
    let zoom_pan = (1.0 / zoom).clamp(0.06, 5.0);
    let key_speed = KEY_PAN * dt * zoom_pan * if fast { 2.2 } else { 1.0 };

    // Default binds are WASD; arrow keys always alias (classic RTS) even if WASD is rebound.
    let mut pan = Vec2::ZERO;
    if keys.pressed(bindings.map_pan_west) || keys.pressed(KeyCode::ArrowLeft) {
        pan.x -= 1.0;
    }
    if keys.pressed(bindings.map_pan_east) || keys.pressed(KeyCode::ArrowRight) {
        pan.x += 1.0;
    }
    if keys.pressed(bindings.map_pan_north) || keys.pressed(KeyCode::ArrowUp) {
        pan.y += 1.0;
    }
    if keys.pressed(bindings.map_pan_south) || keys.pressed(KeyCode::ArrowDown) {
        pan.y -= 1.0;
    }
    if pan != Vec2::ZERO {
        pose.translation += screen_to_world(pan.normalize() * key_speed).extend(0.0);
    }

    // PixelWorld3D: middle-drag is orbit-rotate (pixel_world_mmb_orbit_system), not pan.
    // Tactical 2D: middle-drag still pans (legacy). Right-drag / Space grip pan in both.
    let grip = keys.pressed(bindings.map_mouse_grip)
        || (!pixel_world && mouse_btn.pressed(MouseButton::Middle))
        || mouse_btn.pressed(MouseButton::Right);
    if grip && !pointer_blocks_mouse {
        let sum = input_frame.pointer_delta;
        // Pixel → world: divide by zoom so super-zoomed pans stay smooth/slow.
        pose.translation += screen_to_world(Vec2::new(-sum.x, sum.y)).extend(0.0)
            * (GRIP_PAN * 0.0022 / zoom)
            * if fast { 1.35 } else { 1.0 };
    }

    if settings.edge_scroll_enabled && !pointer_blocks_mouse {
        if let Ok(win) = windows.single() {
            let size = Vec2::new(win.width(), win.height());
            if let Some(cursor) = win.cursor_position() {
                let nx = (cursor.x / size.x).clamp(0.0, 1.0);
                let ny = (cursor.y / size.y).clamp(0.0, 1.0);
                let mut edge = Vec2::ZERO;
                if nx < EDGE_FRACTION {
                    edge.x -= 1.0;
                } else if nx > 1.0 - EDGE_FRACTION {
                    edge.x += 1.0;
                }
                if ny < EDGE_FRACTION {
                    edge.y += 1.0;
                } else if ny > 1.0 - EDGE_FRACTION {
                    edge.y -= 1.0;
                }
                if edge != Vec2::ZERO {
                    pose.translation += screen_to_world(edge.normalize() * EDGE_PAN * dt * zoom_pan)
                        .extend(0.0)
                        * if fast { 1.4 } else { 1.0 };
                }
            }
        }
    }

    let zoom_key = 4.0 * dt;
    if keys.pressed(bindings.map_zoom_in) {
        let s = sanitize_map_zoom_input(pose.scale.x * (1.0 + zoom_key));
        pose.scale = Vec3::splat(s);
    }
    if keys.pressed(bindings.map_zoom_out) {
        let s = sanitize_map_zoom_input(pose.scale.x / (1.0 + zoom_key));
        pose.scale = Vec3::splat(s);
    }

    if keys.just_pressed(bindings.map_rotate_ccw) {
        pose.rotation *= Quat::from_rotation_z(ROTATE_STEP);
    }
    if keys.just_pressed(bindings.map_rotate_cw) {
        pose.rotation *= Quat::from_rotation_z(-ROTATE_STEP);
    }

    let mut scale = sanitize_map_zoom_input(pose.scale.x);
    if pixel_world {
        scale = crate::render::pixel_world::clamp_pixel_world_zoom(scale);
    }
    pose.scale = Vec3::splat(scale);
    let clamped = clamp_map_camera_translation_xy(
        Vec2::new(pose.translation.x, pose.translation.y),
        scale,
        world,
        viewport,
    );
    pose.translation.x = clamped.x;
    pose.translation.y = clamped.y;
    pose.translation.z = MAIN_WORLD_CAMERA_Z;

    if locals.before_apply.as_ref() == Some(&pose) {
        return;
    }

    if locals
        .before_apply
        .as_ref()
        .is_some_and(|b| (b.scale.x - pose.scale.x).abs() > 1e-6)
    {
        bevy::log::info!(
            target: "map_camera_zoom",
            "KEY_ZOOM scale {:.4} -> {:.4}",
            locals.before_apply.as_ref().map(|b| b.scale.x).unwrap_or(0.0),
            pose.scale.x
        );
    }

    commit_map_camera_pose_to_view_authority_simple(authority.as_mut(), &pose);
    // Same-frame presentation seed; DeriveDesired fills MapCameraDesired next in set chain.
    tf.translation = pose.translation;
    tf.rotation = pose.rotation;
}

/// Returns true when scroll changed the pose value (caller commits authority — not an ECS writer).
#[must_use]
pub fn apply_map_camera_wheel_zoom(
    scroll: f32,
    params: &WorldGenParams,
    fill: &SimulationMapViewport,
    tex_extent: Vec2,
    pose: &mut MapCameraDesired,
) -> bool {
    if scroll.abs() < f32::EPSILON {
        return false;
    }
    let world_w = params.width as f32;
    let world_h = params.height as f32;
    if world_w <= 0.0 || world_h <= 0.0 {
        return false;
    }
    let viewport = map_camera_rtt_view_pixels(fill, tex_extent);

    let before_scale = pose.scale.x;
    // Normalize raw OS/pixel scroll into a small notch count so high-res wheels stay smooth.
    let notches = scroll.signum() * scroll.abs().min(4.0);
    let z = ZOOM_FACTOR.powf(notches);
    let scale = sanitize_map_zoom_input(pose.scale.x * z);
    if (scale - before_scale).abs() < 1e-6 {
        return false;
    }
    pose.scale = Vec3::splat(scale);
    let clamped = clamp_map_camera_translation_xy(
        Vec2::new(pose.translation.x, pose.translation.y),
        scale,
        Vec2::new(world_w, world_h),
        viewport,
    );
    pose.translation.x = clamped.x;
    pose.translation.y = clamped.y;
    pose.translation.z = MAIN_WORLD_CAMERA_Z;
    true
}

/// True when tactical map wheel zoom must not run (world preview only).
#[inline]
fn tactical_map_wheel_zoom_blocked(active: &ActiveMapViewInput) -> bool {
    active.blocks_main_world_map_camera_input()
}

/// Single scroll source for tactical wheel zoom (Update — OS accumulators + InputFrame mirror).
#[inline]
fn resolve_tactical_map_wheel_scroll(
    scroll_acc: &AccumulatedMouseScroll,
    input_frame: &InputFrame,
    wheel_events: &mut MessageReader<MouseWheel>,
) -> f32 {
    let os = scroll_acc.delta.y + scroll_acc.delta.x * 0.25;
    if os.abs() >= f32::EPSILON {
        return os;
    }
    if input_frame.scroll_delta.abs() >= f32::EPSILON {
        return input_frame.scroll_delta;
    }
    let mut sum = 0.0f32;
    for ev in wheel_events.read() {
        sum += ev.y + ev.x * 0.25;
    }
    sum
}

/// Gate + viewport surface reads for tactical wheel zoom.
#[derive(SystemParam)]
struct MapCamWheelGate<'w, 's> {
    state: Res<'w, State<BaseState>>,
    active_map_surface: Res<'w, ActiveMapViewInput>,
    params: Res<'w, WorldGenParams>,
    fill: Res<'w, SimulationMapViewport>,
    tex: Res<'w, SimulationMapTexture>,
    images: Res<'w, Assets<Image>>,
    map_fill_interaction: Query<'w, 's, &'static DeprecatedInteraction, With<SimulationMapViewportFill>>,
}

/// Scroll / key / mode inputs for tactical wheel zoom.
#[derive(SystemParam)]
struct MapCamWheelInput<'w, 's> {
    scroll_acc: Res<'w, AccumulatedMouseScroll>,
    input_frame: Res<'w, InputFrame>,
    wheel_events: MessageReader<'w, 's, MouseWheel>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    ghost: Option<Res<'w, crate::construction::BuildGhostState>>,
    world_mode: Option<Res<'w, crate::gui::WorldPresentationMode>>,
}

/// Authority + camera writers for wheel zoom commits.
#[derive(SystemParam)]
struct MapCamWheelWrite<'w, 's> {
    authority: ResMut<'w, ViewProjectionAuthority>,
    q_cam: Query<'w, 's, &'static mut Transform, With<MainWorldCamera>>,
}

/// Sole tactical map wheel zoom — runs in Update after pan/keys, before derive.
fn map_camera_wheel_zoom_system(
    gate: MapCamWheelGate,
    input: MapCamWheelInput,
    write: MapCamWheelWrite,
) {
    let MapCamWheelGate {
        state,
        active_map_surface,
        params,
        fill,
        tex,
        images,
        map_fill_interaction,
    } = gate;
    let MapCamWheelInput {
        scroll_acc,
        input_frame,
        mut wheel_events,
        keys,
        ghost,
        world_mode,
    } = input;
    let MapCamWheelWrite {
        mut authority,
        mut q_cam,
    } = write;

    let _perf = crate::render::PerfScope::new("map_camera_wheel");
    if !matches!(state.get(), BaseState::Simulation | BaseState::Editor) {
        return;
    }
    if tactical_map_wheel_zoom_blocked(active_map_surface.as_ref()) {
        return;
    }
    if !map_fill_interaction
        .single()
        .map(map_fill_accepts_pointer)
        .unwrap_or(false)
    {
        return;
    }
    let scroll = resolve_tactical_map_wheel_scroll(
        scroll_acc.as_ref(),
        input_frame.as_ref(),
        &mut wheel_events,
    );
    if scroll.abs() < f32::EPSILON {
        return;
    }
    // Yield wheel to building Adjust Ctrl/Shift modifiers (TRIAGE-BUILD-CLICK-PLACE-001).
    if let Some(g) = ghost.as_deref() {
        if crate::construction::build_adjust_blocks_map_wheel(g, keys.as_ref()) {
            return;
        }
    }

    let Ok(mut tf) = q_cam.single_mut() else {
        return;
    };
    let mut pose = map_camera_pose_seed_from_authority(authority.as_ref(), tf.as_ref());
    let before = pose.scale.x;
    let tex_extent = simulation_map_texture_extent(tex.as_ref(), images.as_ref());
    if apply_map_camera_wheel_zoom(
        scroll,
        params.as_ref(),
        fill.as_ref(),
        tex_extent,
        &mut pose,
    ) {
        if world_mode.as_deref().is_some_and(|m| m.is_pixel_world()) {
            // Voxel view zoom range (px per tile at the focus).
            let s = crate::render::pixel_world::clamp_pixel_world_zoom(pose.scale.x);
            if (s - before).abs() < 1e-6 {
                return;
            }
            pose.scale = Vec3::splat(s);
        }
        commit_map_camera_pose_to_view_authority_simple(authority.as_mut(), &pose);
        tf.translation = pose.translation;
        bevy::log::info!(
            target: "map_camera_zoom",
            "WHEEL_APPLIED scroll={scroll:.3} zoom {before:.4} -> {:.4}",
            pose.scale.x
        );
    }
}

fn apply_main_world_camera_ortho_core(
    camera: &mut Camera,
    tf: &mut Transform,
    proj: &mut Projection,
    fill: &SimulationMapViewport,
    tex_extent: Vec2,
    desired: &MapCameraDesired,
    params: &WorldGenParams,
    palette: &UiPalette,
    ortho_trace: &mut MainWorldCameraOrthoTrace,
    zoom_audit: &mut MapCameraZoomAudit,
) {
    // Offscreen RTT: Bevy sets viewport from the Image render target (pixel_grid_snap pattern).
    camera.viewport = None;

    let view_px = map_camera_rtt_view_pixels(fill, tex_extent);
    let zoom = desired.scale.x.max(1e-4);

    tf.translation = desired.translation;
    tf.rotation = desired.rotation;

    let world_w = params.width as f32;
    let world_h = params.height as f32;
    let (fixed_w, fixed_h) = orthographic_fixed_world_span(view_px, zoom, world_w, world_h);

    ortho_trace.fixed_width = fixed_w;
    ortho_trace.fixed_height = fixed_h;
    ortho_trace.view_pixels = view_px;
    ortho_trace.authority_zoom = zoom;
    ortho_trace.desired_zoom = zoom;
    ortho_trace.camera_center = desired.translation.truncate();

    zoom_audit.ortho_fixed_w = fixed_w;
    zoom_audit.ortho_fixed_h = fixed_h;
    zoom_audit.view_px = view_px;
    zoom_audit.authority_zoom = zoom;
    zoom_audit.desired_zoom = zoom;

    apply_simulation_map_camera_clear(camera, palette);

    let Projection::Orthographic(ref mut ortho) = *proj else {
        return;
    };
    tf.scale = Vec3::ONE;
    ortho.scale = 1.0;
    ortho.scaling_mode = bevy::camera::ScalingMode::Fixed {
        width: fixed_w,
        height: fixed_h,
    };
    ortho.viewport_origin = Vec2::new(0.5, 0.5);
}

fn apply_main_world_camera_ortho_immediate(
    fill: Res<SimulationMapViewport>,
    desired: Res<MapCameraDesiredRes>,
    tex: Res<SimulationMapTexture>,
    images: Res<Assets<Image>>,
    params: Res<WorldGenParams>,
    palette: Res<UiPalette>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut ortho_trace: ResMut<MainWorldCameraOrthoTrace>,
    mut zoom_audit: ResMut<MapCameraZoomAudit>,
    mut q: Query<(&mut Camera, &mut Transform, &mut Projection), With<MainWorldCamera>>,
    world_mode: Option<Res<crate::gui::WorldPresentationMode>>,
) {
    let Ok((mut camera, mut tf, mut proj)) = q.single_mut() else {
        return;
    };
    let Ok(win) = windows.single() else {
        camera.is_active = false;
        return;
    };
    if !crate::render::primary_window_logical_presentable(win.width(), win.height()) {
        camera.is_active = false;
        return;
    }
    // PixelWorld3D renders the same RTT through `PixelWorldCamera`; one camera per frame.
    camera.is_active = !world_mode.as_deref().is_some_and(|m| m.is_pixel_world());
    let tex_extent = simulation_map_texture_extent(tex.as_ref(), images.as_ref());
    apply_main_world_camera_ortho_core(
        &mut camera,
        &mut tf,
        &mut proj,
        fill.as_ref(),
        tex_extent,
        desired.as_ref(),
        params.as_ref(),
        palette.as_ref(),
        ortho_trace.as_mut(),
        zoom_audit.as_mut(),
    );
}

/// RTS input → authority without trace param (keeps system under Bevy param limit).
fn commit_map_camera_pose_to_view_authority_simple(
    authority: &mut ViewProjectionAuthority,
    desired: &MapCameraDesired,
) {
    use crate::render::view_runtime::ViewAuthorityWriter;
    use crate::render::view_runtime::ViewSurfaceId;

    let cam = crate::gui::view_authority::view_camera_state_from_map_camera_desired(desired);
    authority.commit_pose(ViewSurfaceId::WorldMain, cam, ViewAuthorityWriter::MapCameraInput);
    authority.commit_pose(
        ViewSurfaceId::SimulationMap,
        cam,
        ViewAuthorityWriter::MapCameraInput,
    );
}

/// Sole body that writes [`MapCameraDesired`] + [`MapCameraDesiredRes`] from WorldMain authority.
///
/// Used by [`derive_map_camera_desired_from_view_authority`] (Update) and callable after an OnEnter
/// authority commit when a same-tick mirror is required (RPC-2-003 frame-0 helper).
#[must_use]
pub fn apply_derived_map_camera_desired(
    authority: &ViewProjectionAuthority,
    desired_res: &mut MapCameraDesiredRes,
    cam_desired: Option<&mut MapCameraDesired>,
) -> bool {
    use crate::render::view_runtime::ViewSurfaceId;
    let Some(cam) = authority
        .surface(ViewSurfaceId::WorldMain)
        .map(|s| s.camera)
    else {
        return false;
    };
    let next = MapCameraDesired {
        translation: Vec3::new(cam.translation.x, cam.translation.y, MAIN_WORLD_CAMERA_Z),
        scale: Vec3::splat(cam.zoom.max(1e-4)),
        rotation: Quat::from_rotation_z(cam.rotation),
    };
    if desired_res.0 == next {
        return false;
    }
    desired_res.0 = next.clone();
    if let Some(d) = cam_desired {
        *d = next;
    }
    true
}

/// Mirror WorldMain authority onto the camera component + resource (sole production schedule writer).
pub fn derive_map_camera_desired_from_view_authority(
    authority: Res<ViewProjectionAuthority>,
    mut desired_res: ResMut<MapCameraDesiredRes>,
    mut q_cam: Query<&mut MapCameraDesired, With<MainWorldCamera>>,
) {
    // PERF-INSTR-VFX-001: name this system inside the `map_cam` wall bracket (STALL/PERF only).
    let _perf = crate::render::PerfScope::new("upd_map_camera_derive");
    let mut cam = q_cam.single_mut().ok();
    let _ = apply_derived_map_camera_desired(
        authority.as_ref(),
        desired_res.as_mut(),
        cam.as_deref_mut(),
    );
}

/// PostUpdate ortho refresh after UI fill measure.
pub fn sync_main_world_camera_projection(
    fill: Res<SimulationMapViewport>,
    desired: Res<MapCameraDesiredRes>,
    tex: Res<SimulationMapTexture>,
    images: Res<Assets<Image>>,
    params: Res<WorldGenParams>,
    palette: Res<UiPalette>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut ortho_trace: ResMut<MainWorldCameraOrthoTrace>,
    mut zoom_audit: ResMut<MapCameraZoomAudit>,
    cfg: Option<Res<DebugRenderTraceConfig>>,
    mut q: Query<(&mut Camera, &mut Transform, &mut Projection), With<MainWorldCamera>>,
    world_mode: Option<Res<crate::gui::WorldPresentationMode>>,
) {
    let Ok((mut camera, mut tf, mut proj)) = q.single_mut() else {
        return;
    };
    let Ok(win) = windows.single() else {
        camera.viewport = None;
        camera.is_active = false;
        return;
    };
    if !crate::render::primary_window_logical_presentable(win.width(), win.height()) {
        camera.viewport = None;
        camera.is_active = false;
        return;
    }
    // PixelWorld3D renders the same RTT through `PixelWorldCamera`; one camera per frame.
    camera.is_active = !world_mode.as_deref().is_some_and(|m| m.is_pixel_world());
    let tex_extent = simulation_map_texture_extent(tex.as_ref(), images.as_ref());
    apply_main_world_camera_ortho_core(
        &mut camera,
        &mut tf,
        &mut proj,
        fill.as_ref(),
        tex_extent,
        desired.as_ref(),
        params.as_ref(),
        palette.as_ref(),
        ortho_trace.as_mut(),
        zoom_audit.as_mut(),
    );

    if cfg.as_ref().is_some_and(|c| c.camera_sync_trace) {
        trace_camera_sync(
            cfg.as_ref().unwrap(),
            &format!(
                "rtt view_px=({:.0},{:.0}) fixed=({:.1},{:.1}) zoom={:.3}",
                ortho_trace.view_pixels.x,
                ortho_trace.view_pixels.y,
                ortho_trace.fixed_width,
                ortho_trace.fixed_height,
                ortho_trace.desired_zoom
            ),
        );
    }
}

/// End-of-frame zoom audit — logs drift between authority, desired, and ortho fit.
pub fn map_camera_zoom_audit_system(
    frame: Res<FrameCount>,
    authority: Res<ViewProjectionAuthority>,
    desired: Res<MapCameraDesiredRes>,
    ortho: Res<MainWorldCameraOrthoTrace>,
    mut audit: ResMut<MapCameraZoomAudit>,
) {
    use crate::render::view_runtime::ViewSurfaceId;
    audit.frame = frame.0;
    audit.authority_zoom = authority
        .surface(ViewSurfaceId::WorldMain)
        .map(|s| s.camera.zoom)
        .unwrap_or(0.0);
    audit.desired_zoom = desired.scale.x;
    audit.ortho_fixed_w = ortho.fixed_width;
    audit.ortho_fixed_h = ortho.fixed_height;
    audit.view_px = ortho.view_pixels;

    let auth_des_drift = (audit.authority_zoom - audit.desired_zoom).abs();
    if auth_des_drift > 0.02 {
        bevy::log::warn!(
            target: "map_camera_zoom",
            "AUTH_DESIRED_DRIFT frame={} auth={:.4} desired={:.4}",
            frame.0,
            audit.authority_zoom,
            audit.desired_zoom
        );
    }

    bevy::log::debug!(
        target: "map_camera_zoom",
        "FRAME frame={} auth_z={:.4} des_z={:.4} fixed=({:.1},{:.1}) view_px=({:.0},{:.0})",
        frame.0,
        audit.authority_zoom,
        audit.desired_zoom,
        audit.ortho_fixed_w,
        audit.ortho_fixed_h,
        audit.view_px.x,
        audit.view_px.y,
    );
}
fn map_camera_smooth_toward_desired(
    cfg: Res<DebugRenderTraceConfig>,
    time: Res<Time>,
    state: Res<State<BaseState>>,
    desired: Res<MapCameraDesiredRes>,
    params: Res<WorldGenParams>,
    fill: Res<SimulationMapViewport>,
    tex: Res<SimulationMapTexture>,
    images: Res<Assets<Image>>,
    mut q_cam: Query<&mut Transform, With<MainWorldCamera>>,
    mut last_desired_scale: Local<f32>,
    mut last_trace: Local<u64>,
) {
    // PERF-INSTR-VFX-001: name this system inside the `map_cam` wall bracket (STALL/PERF only).
    let _perf = crate::render::PerfScope::new("upd_map_camera_smooth");
    if !matches!(state.get(), BaseState::Simulation | BaseState::Editor) {
        return;
    }
    let dt = time.delta_secs().clamp(0.0, MAX_CAMERA_SMOOTH_DT_SECS);
    if dt <= 0.0 {
        return;
    }
    let zoom_axis_changed =
        (*last_desired_scale - desired.scale.x).abs() > MAP_ZOOM_AXIS_SNAP_EPS;
    *last_desired_scale = desired.scale.x;
    let Ok(mut xf) = q_cam.single_mut() else {
        return;
    };
    if !zoom_axis_changed {
        let pan_rest = xf
            .translation
            .truncate()
            .distance_squared(desired.translation.truncate())
            <= MAP_CAMERA_AT_REST_EPS * MAP_CAMERA_AT_REST_EPS;
        let rot_rest = xf.rotation.dot(desired.rotation).abs() >= 1.0 - 1.0e-5;
        if pan_rest && rot_rest {
            xf.scale = Vec3::ONE;
            return;
        }
    }
    let k = 1.0 - (-dt * SMOOTH_LAMBDA).exp();
    if zoom_axis_changed {
        xf.translation = desired.translation;
        xf.rotation = desired.rotation;
    } else {
        xf.translation = xf.translation.lerp(desired.translation, k);
        xf.rotation = xf.rotation.slerp(desired.rotation, k);
    }
    xf.scale = Vec3::ONE;
    {
        let tex_extent = simulation_map_texture_extent(tex.as_ref(), images.as_ref());
        let viewport = map_camera_rtt_view_pixels(fill.as_ref(), tex_extent);
        let world_size = Vec2::new(params.width as f32, params.height as f32);
        if world_size.x > 0.0 && world_size.y > 0.0 {
            let scale = desired.scale.x;
            let c = clamp_map_camera_translation_xy(
                Vec2::new(xf.translation.x, xf.translation.y),
                scale,
                world_size,
                viewport,
            );
            xf.translation.x = c.x;
            xf.translation.y = c.y;
        }
    }
    if cfg.camera_sync_trace {
        *last_trace = last_trace.wrapping_add(1);
        if (*last_trace).is_multiple_of(30) {
            let win = format!(
                "{:.0}x{:.0}",
                fill.window_logical.x,
                fill.window_logical.y
            );
            trace_camera_sync(
                &cfg,
                &format!(
                    "main_world_camera desired=({:.1},{:.1}) scale={:.3} transform=({:.1},{:.1}) scale={:.3} window={win}",
                    desired.translation.x,
                    desired.translation.y,
                    desired.scale.x,
                    xf.translation.x,
                    xf.translation.y,
                    xf.scale.x,
                ),
            );
        }
    }
}

/// Primary-window cursor (**logical** px) → world **XY** on the `z = 0` plane for orthographic [`Camera2d`].
#[must_use]
pub fn primary_cursor_world_xy(
    camera: &Camera,
    camera_transform: &GlobalTransform,
    _window: &Window,
    cursor_logical: Vec2,
) -> Option<Vec2> {
    let ray = camera
        .viewport_to_world(camera_transform, cursor_logical)
        .ok()?;
    let o = ray.origin;
    let d = ray.direction;
    if d.z.abs() < 1e-5 {
        return None;
    }
    let t = -o.z / d.z;
    if !t.is_finite() {
        return None;
    }
    let p = o + *d * t;
    Some(Vec2::new(p.x, p.y))
}

#[must_use]
pub fn sim_map_image_rect(map_vp: &SimulationMapViewport) -> bevy::prelude::Rect {
    bevy::prelude::Rect::from_corners(
        bevy::prelude::Vec2::new(map_vp.min.x, map_vp.min.y),
        bevy::prelude::Vec2::new(map_vp.max.x, map_vp.max.y),
    )
}

/// Visible world span for the tactical map RTT ortho — matches [`orthographic_fixed_world_span`] on [`MainWorldCamera`].
#[must_use]
pub fn sim_map_visible_world_span(
    map_vp: &SimulationMapViewport,
    zoom: f32,
    world_w: f32,
    world_h: f32,
) -> (f32, f32) {
    orthographic_fixed_world_span(map_vp.logical_size(), zoom.max(1e-6), world_w, world_h)
}

/// Visible world span for the live tactical camera (RTT fill rect).
#[must_use]
pub fn tactical_visible_world_span(
    _window_px: Vec2,
    map_vp: &SimulationMapViewport,
    tex_extent: Vec2,
    zoom: f32,
    world_w: f32,
    world_h: f32,
) -> (f32, f32) {
    let view_px = map_camera_rtt_view_pixels(map_vp, tex_extent);
    orthographic_fixed_world_span(view_px, zoom.max(1e-6), world_w, world_h)
}

/// World XY → egui screen (matches [`MainWorldCamera`] ortho over fill rect).
#[must_use]
pub fn sim_map_world_xy_to_screen(
    world_xy: Vec2,
    desired: &MapCameraDesired,
    map_vp: &SimulationMapViewport,
    world_w: f32,
    world_h: f32,
) -> Option<bevy::prelude::Vec2> {
    sim_map_world_xy_to_screen_with_window(world_xy, desired, map_vp, world_w, world_h, None)
}

/// Like [`sim_map_world_xy_to_screen`] with optional texture extent override.
#[must_use]
pub fn sim_map_world_xy_to_screen_with_window(
    world_xy: Vec2,
    desired: &MapCameraDesired,
    map_vp: &SimulationMapViewport,
    world_w: f32,
    world_h: f32,
    tex_extent: Option<Vec2>,
) -> Option<bevy::prelude::Vec2> {
    if !map_vp.is_adequate_for_camera() {
        return None;
    }
    let zoom = desired.scale.x.abs().max(1e-6);
    let cam = desired.translation.truncate();
    let rect = sim_map_image_rect(map_vp);
    let extent = tex_extent.unwrap_or(map_vp.logical_size());
    let (fw, fh) = tactical_visible_world_span(Vec2::ZERO, map_vp, extent, zoom, world_w, world_h);
    let sx = rect.center().x + (world_xy.x - cam.x) * (rect.width() / fw.max(1e-6));
    // World +Y is north; egui screen +Y is down — negate so map overlays track zoom/pan.
    let sy = rect.center().y - (world_xy.y - cam.y) * (rect.height() / fh.max(1e-6));
    Some(bevy::prelude::Vec2::new(sx, sy))
}

/// World XY → egui using the **last ortho** written to [`MainWorldCamera`] (pixel-perfect vs RTT).
#[must_use]
pub fn sim_map_world_xy_to_screen_with_ortho(
    world_xy: Vec2,
    map_vp: &SimulationMapViewport,
    ortho: &MainWorldCameraOrthoTrace,
) -> Option<bevy::prelude::Vec2> {
    if !map_vp.is_adequate_for_camera() {
        return None;
    }
    if ortho.fixed_width <= 0.0 || ortho.fixed_height <= 0.0 {
        return None;
    }
    // RTT ImageNode stretches to the full fill rect — do not letterbox here.
    let rect = sim_map_image_rect(map_vp);
    let fw = ortho.fixed_width.max(1e-6);
    let fh = ortho.fixed_height.max(1e-6);
    let center = ortho.camera_center;
    let sx = rect.center().x + (world_xy.x - center.x) * (rect.width() / fw);
    let sy = rect.center().y - (world_xy.y - center.y) * (rect.height() / fh);
    Some(bevy::prelude::Vec2::new(sx, sy))
}

/// Inverse of [`sim_map_world_xy_to_screen_with_ortho`] — cursor → world on the tactical map plane.
#[must_use]
pub fn sim_map_screen_to_world_xy_with_ortho(
    screen_logical: Vec2,
    map_vp: &SimulationMapViewport,
    ortho: &MainWorldCameraOrthoTrace,
) -> Option<Vec2> {
    if !map_vp.is_adequate_for_camera() {
        return None;
    }
    if ortho.fixed_width <= 0.0 || ortho.fixed_height <= 0.0 {
        return None;
    }
    let rect = sim_map_image_rect(map_vp);
    let fw = ortho.fixed_width.max(1e-6);
    let fh = ortho.fixed_height.max(1e-6);
    let center = ortho.camera_center;
    let dx = (screen_logical.x - rect.center().x) * fw / rect.width().max(1.0);
    let dy = -(screen_logical.y - rect.center().y) * fh / rect.height().max(1.0);
    Some(Vec2::new(center.x + dx, center.y + dy))
}

/// Axis-aligned world tile bounds → egui rect (tracks zoom via [`MainWorldCameraOrthoTrace`]).
#[must_use]
pub fn sim_map_world_aabb_to_screen_with_ortho(
    min_tile: Vec2,
    max_tile: Vec2,
    map_vp: &SimulationMapViewport,
    ortho: &MainWorldCameraOrthoTrace,
) -> Option<bevy::prelude::Rect> {
    let corners = [
        Vec2::new(min_tile.x, min_tile.y),
        Vec2::new(max_tile.x, min_tile.y),
        Vec2::new(max_tile.x, max_tile.y),
        Vec2::new(min_tile.x, max_tile.y),
    ];
    let mut min_s = bevy::prelude::Vec2::new(f32::INFINITY, f32::INFINITY);
    let mut max_s = bevy::prelude::Vec2::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
    let mut projected = 0u32;
    for world_xy in corners {
        let Some(p) = sim_map_world_xy_to_screen_with_ortho(world_xy, map_vp, ortho) else {
            continue;
        };
        min_s.x = min_s.x.min(p.x);
        min_s.y = min_s.y.min(p.y);
        max_s.x = max_s.x.max(p.x);
        max_s.y = max_s.y.max(p.y);
        projected += 1;
    }
    if projected < 2 {
        return None;
    }
    Some(bevy::prelude::Rect::from_corners(min_s, max_s))
}

/// Inverse of [`sim_map_world_xy_to_screen`] — logical cursor → world XY.
#[must_use]
pub fn sim_map_screen_to_world_xy(
    screen_logical: Vec2,
    desired: &MapCameraDesired,
    map_vp: &SimulationMapViewport,
    world_w: f32,
    world_h: f32,
) -> Option<Vec2> {
    sim_map_screen_to_world_xy_with_window(
        screen_logical,
        desired,
        map_vp,
        world_w,
        world_h,
        None,
    )
}

/// Like [`sim_map_screen_to_world_xy`] with optional texture extent override.
#[must_use]
pub fn sim_map_screen_to_world_xy_with_window(
    screen_logical: Vec2,
    desired: &MapCameraDesired,
    map_vp: &SimulationMapViewport,
    world_w: f32,
    world_h: f32,
    tex_extent: Option<Vec2>,
) -> Option<Vec2> {
    if !map_vp.is_adequate_for_camera() {
        return None;
    }
    let zoom = desired.scale.x.abs().max(1e-6);
    let cam = desired.translation.truncate();
    let rect = sim_map_image_rect(map_vp);
    let extent = tex_extent.unwrap_or(map_vp.logical_size());
    let (fw, fh) = tactical_visible_world_span(Vec2::ZERO, map_vp, extent, zoom, world_w, world_h);
    let dx = (screen_logical.x - rect.center().x) * fw / rect.width().max(1.0);
    let dy = -(screen_logical.y - rect.center().y) * fh / rect.height().max(1.0);
    Some(Vec2::new(cam.x + dx, cam.y + dy))
}

/// Primary-window cursor → world XY on the tactical map (RTT fill rect in HUD layout).
#[must_use]
pub fn sim_map_cursor_world_xy(
    cursor_logical: Vec2,
    desired: &MapCameraDesired,
    map_vp: &SimulationMapViewport,
    world_w: f32,
    world_h: f32,
) -> Option<Vec2> {
    if map_vp.valid && !map_vp.contains_cursor(cursor_logical) {
        return None;
    }
    sim_map_screen_to_world_xy(cursor_logical, desired, map_vp, world_w, world_h)
}

/// Horizontal XY on the tactical map plane from a world [`Vec3`].
///
/// Construction path tools use `Vec3(x, 0, row)` (grid row in **Z**); the live map camera and
/// fallback raster use **XY** (`row` ↔ world **Y**). When `y ≈ 0`, row is read from `z`.
#[inline]
#[must_use]
pub fn map_plane_horizontal_xy(world: Vec3) -> Vec2 {
    if world.y.abs() < 1e-4 {
        Vec2::new(world.x, world.z)
    } else {
        Vec2::new(world.x, world.y)
    }
}

/// [`sim_map_world_xy_to_screen`] for world-space [`Vec3`] via [`map_plane_horizontal_xy`].
#[must_use]
pub fn sim_map_world_vec3_to_screen(
    world: Vec3,
    desired: &MapCameraDesired,
    map_vp: &SimulationMapViewport,
    world_w: f32,
    world_h: f32,
) -> Option<bevy::prelude::Vec2> {
    sim_map_world_xy_to_screen(map_plane_horizontal_xy(world), desired, map_vp, world_w, world_h)
}

/// Legacy alias — [`sync_main_world_camera_projection`].
pub use sync_main_world_camera_projection as sync_main_world_camera_viewport_and_projection;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_map_camera_wheel_zoom_commits_authority() {
        use crate::render::view_runtime::{ViewAuthorityWriter, ViewProjectionAuthority, ViewSurfaceId};

        let mut authority = ViewProjectionAuthority::default();
        authority.commit_pose(
            ViewSurfaceId::WorldMain,
            crate::gui::ViewCameraState {
                translation: Vec2::new(100.0, 200.0),
                zoom: 1.0,
                rotation: 0.0,
            },
            ViewAuthorityWriter::MapCameraInput,
        );
        let mut vp = SimulationMapViewport::default();
        vp.valid = true;
        vp.min = Vec2::ZERO;
        vp.max = Vec2::new(800.0, 600.0);
        let params = WorldGenParams {
            width: 512,
            height: 512,
            ..Default::default()
        };
        let mut pose = crate::gui::view_authority::map_camera_desired_from_view_authority(&authority);
        assert!(apply_map_camera_wheel_zoom(
            1.0,
            &params,
            &vp,
            Vec2::new(800.0, 600.0),
            &mut pose,
        ));
        assert!(pose.scale.x > 1.0, "wheel must increase zoom");
        commit_map_camera_pose_to_view_authority_simple(&mut authority, &pose);
        let zoom = authority
            .surface(ViewSurfaceId::WorldMain)
            .map(|s| s.camera.zoom)
            .unwrap_or(0.0);
        assert!(
            (zoom - pose.scale.x).abs() < 1e-5,
            "wheel path must commit zoom to ViewProjectionAuthority"
        );
        assert_eq!(
            authority
                .last_pose_writer
                .get(&ViewSurfaceId::WorldMain)
                .copied(),
            Some(ViewAuthorityWriter::MapCameraInput)
        );
    }

    #[test]
    fn sim_map_projection_matches_ortho_aspect() {
        let mut vp = SimulationMapViewport::default();
        vp.valid = true;
        vp.min = Vec2::new(100.0, 50.0);
        vp.max = Vec2::new(900.0, 550.0);
        let desired = MapCameraDesired {
            translation: Vec3::new(2048.0, 2048.0, 0.0),
            scale: Vec3::splat(2.0),
            ..Default::default()
        };
        let world = Vec2::new(2048.0, 2048.0);
        let screen = sim_map_world_xy_to_screen(world, &desired, &vp, 4096.0, 4096.0).unwrap();
        let rect = sim_map_image_rect(&vp);
        assert!((screen.x - rect.center().x).abs() < 2.0);
        assert!((screen.y - rect.center().y).abs() < 2.0);
        let north = Vec2::new(2048.0, 2148.0);
        let north_screen = sim_map_world_xy_to_screen(north, &desired, &vp, 4096.0, 4096.0).unwrap();
        assert!(
            north_screen.y < rect.center().y,
            "world +Y must project above map center on screen"
        );
        let back = sim_map_screen_to_world_xy(Vec2::new(screen.x, screen.y), &desired, &vp, 4096.0, 4096.0)
            .unwrap();
        let ortho = MainWorldCameraOrthoTrace {
            fixed_width: 400.0,
            fixed_height: 250.0,
            view_pixels: Vec2::new(800.0, 500.0),
            desired_zoom: 2.0,
            camera_center: desired.translation.truncate(),
            ..Default::default()
        };
        let auth = sim_map_world_xy_to_screen_with_ortho(world, &vp, &ortho).unwrap();
        assert!((auth.x - screen.x).abs() < 2.0);
        assert!((auth.y - screen.y).abs() < 2.0);
        assert!((back.x - world.x).abs() < 0.5);
        assert!((back.y - world.y).abs() < 0.5);
    }

    #[test]
    fn clamp_allows_centering_world_edge() {
        let world = Vec2::new(200.0, 100.0);
        let viewport = Vec2::new(400.0, 150.0);
        let scale = 2.0;
        let c = clamp_map_camera_translation_xy(Vec2::ZERO, scale, world, viewport);
        assert!((c.x).abs() < 1e-3, "should allow centering west edge");
        assert!((c.y).abs() < 1e-3, "should allow centering south edge");
        let far = clamp_map_camera_translation_xy(world, scale, world, viewport);
        assert!((far.x - world.x).abs() < 1e-3);
        assert!((far.y - world.y).abs() < 1e-3);
    }

    #[test]
    fn clamp_rejects_sliding_map_fully_offscreen() {
        let world = Vec2::new(200.0, 100.0);
        let viewport = Vec2::new(400.0, 150.0);
        let scale = 2.0;
        let half = map_visible_half_extents(scale, viewport, world);
        let slack = half * 0.88;
        let c = clamp_map_camera_translation_xy(Vec2::new(-9_999.0, 9_999.0), scale, world, viewport);
        assert!((c.x - (-slack.x)).abs() < 1e-2);
        assert!((c.y - (world.y + slack.y)).abs() < 1e-2);
    }

    #[test]
    fn zoom_limits_allow_deep_zoom_on_large_world() {
        let world = Vec2::new(4096.0, 4096.0);
        let viewport = Vec2::new(1280.0, 720.0);
        let (lo, hi) = map_zoom_limits_for_world(world.x, world.y, viewport);
        assert!(hi > 80.0, "4096² worlds must allow tile-level zoom, got hi={hi}");
        assert!(lo < hi);
    }

    #[test]
    fn clamp_allows_pan_when_zoomed_in() {
        let world = Vec2::new(512.0, 512.0);
        let viewport = Vec2::new(1280.0, 720.0);
        let scale = 40.0;
        let half = map_visible_half_extents(scale, viewport, world);
        assert!(half.x < world.x * 0.5);
        let c = clamp_map_camera_translation_xy(Vec2::new(100.0, 400.0), scale, world, viewport);
        assert!((c.x - 100.0).abs() < 1e-3);
        assert!((c.y - 400.0).abs() < 1e-3);
    }

    #[test]
    fn ortho_projection_scales_with_zoom() {
        let mut vp = SimulationMapViewport::default();
        vp.valid = true;
        vp.min = Vec2::new(0.0, 0.0);
        vp.max = Vec2::new(800.0, 600.0);
        let center = Vec2::new(512.0, 512.0);
        let world = Vec2::new(612.0, 512.0);
        let ortho_lo = MainWorldCameraOrthoTrace {
            fixed_width: 800.0,
            fixed_height: 600.0,
            view_pixels: Vec2::new(800.0, 600.0),
            desired_zoom: 1.0,
            camera_center: center,
            ..Default::default()
        };
        let ortho_hi = MainWorldCameraOrthoTrace {
            fixed_width: 400.0,
            fixed_height: 300.0,
            view_pixels: Vec2::new(800.0, 600.0),
            desired_zoom: 2.0,
            camera_center: center,
            ..Default::default()
        };
        let p_lo = sim_map_world_xy_to_screen_with_ortho(world, &vp, &ortho_lo).unwrap();
        let p_hi = sim_map_world_xy_to_screen_with_ortho(world, &vp, &ortho_hi).unwrap();
        let c = sim_map_world_xy_to_screen_with_ortho(center, &vp, &ortho_lo).unwrap();
        let span_lo = (p_lo.x - c.x).abs();
        let span_hi = (p_hi.x - c.x).abs();
        assert!(span_hi > span_lo * 1.8, "2x zoom should ~double screen span");
    }

    #[test]
    fn ortho_screen_world_roundtrip_preserves_y_axis() {
        let mut vp = SimulationMapViewport::default();
        vp.valid = true;
        vp.min = Vec2::new(100.0, 50.0);
        vp.max = Vec2::new(900.0, 550.0);
        let center = Vec2::new(256.0, 256.0);
        let world = Vec2::new(300.0, 400.0);
        let ortho = MainWorldCameraOrthoTrace {
            fixed_width: 800.0,
            fixed_height: 600.0,
            view_pixels: Vec2::new(800.0, 600.0),
            desired_zoom: 1.0,
            camera_center: center,
            ..Default::default()
        };
        let north = Vec2::new(300.0, 500.0);
        let north_screen =
            sim_map_world_xy_to_screen_with_ortho(north, &vp, &ortho).unwrap();
        let base_screen = sim_map_world_xy_to_screen_with_ortho(world, &vp, &ortho).unwrap();
        assert!(
            north_screen.y < base_screen.y,
            "world +Y must map to smaller screen Y"
        );
        let screen = sim_map_world_xy_to_screen_with_ortho(world, &vp, &ortho).unwrap();
        let back =
            sim_map_screen_to_world_xy_with_ortho(Vec2::new(screen.x, screen.y), &vp, &ortho)
                .unwrap();
        assert!((back.x - world.x).abs() < 0.05);
        assert!((back.y - world.y).abs() < 0.05);
    }

    #[test]
    fn orthographic_fixed_world_span_matches_viewport_aspect() {
        let view = Vec2::new(800.0, 400.0);
        let (w, h) = orthographic_fixed_world_span(view, 2.0, 4096.0, 4096.0);
        assert!((w - 400.0).abs() < 1e-3);
        assert!((h - 200.0).abs() < 1e-3);
        assert!((w / h - 2.0).abs() < 1e-3);
    }

    #[test]
    fn map_plane_horizontal_xy_reads_row_from_z_for_path_tools() {
        let p = Vec3::new(10.0, 0.0, 42.0);
        let xy = map_plane_horizontal_xy(p);
        assert!((xy.x - 10.0).abs() < 1e-5);
        assert!((xy.y - 42.0).abs() < 1e-5);
    }
}

pub use sim_map_world_xy_to_screen as sim_map_world_xy_to_egui;
pub use sim_map_world_xy_to_screen_with_ortho as sim_map_world_xy_to_egui_with_ortho;
pub use sim_map_world_vec3_to_screen as sim_map_world_vec3_to_egui;
