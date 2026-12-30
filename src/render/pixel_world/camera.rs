//! PixelWorld3D camera: a tilted perspective rig over the same map pose the top-down view uses.
//!
//! Pose truth stays [`crate::render::view_runtime::ViewProjectionAuthority`] (WorldMain): pan and
//! zoom input write it exactly as in the top-down view (`map_camera_apply_input`), and this rig
//! reads its mirror ([`MapCameraDesiredRes`]) like the 2D ortho does. The rig adds two things the
//! flat view has no use for:
//! - a free yaw and pitch ([`PixelWorldCameraRig`]): middle-mouse drag orbits (left/right) and
//!   tilts (up/down); Q / E turn a quarter ([`crate::gui::InputBindings`]); the camera eases to it;
//! - a focus height sampled from the voxel field, so the camera orbits the ground under it.
//!
//! The camera renders into the same RTT image ([`SimulationMapTexture`]) the top-down camera
//! uses; exactly one of the two is active, decided by [`crate::gui::WorldPresentationMode`].
//! [`PixelWorldCameraFrame`] records the projection actually rendered, which picking reads.
//!
//! **LGT-06 / tonemap_hdr:** PixelWorld keeps `Tonemapping::None` (display-referred palette on
//! the shared SDR RTT — fire-at-night readability; voxels in scope). See
//! [`crate::render::view_runtime::tonemap_hdr`].

use bevy::camera::{ClearColorConfig, RenderTarget};
use bevy::camera::visibility::RenderLayers;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::field::PixelWorldTerrainField;
use super::{tile_to_world3, PIXEL_WORLD_RENDER_LAYER};
use crate::engine::states::BaseState;
use crate::gui::tactical::map_camera::map_camera_rtt_view_pixels;
use crate::gui::tactical::sim_map_rtt::simulation_map_texture_extent;
use crate::gui::{MapCameraDesiredRes, SimulationMapTexture, SimulationMapViewport, WorldPresentationMode};

/// Zoom (screen px per tile at the focus) the voxel view accepts. Below the floor the whole world
/// is already in view; above the ceiling a single column fills the screen.
pub const PIXEL_WORLD_ZOOM_RANGE: (f32, f32) = (1.5, 64.0);

/// Default camera pitch below the horizon.
const PITCH_DEG: f32 = 52.0;
/// Pitch range a middle-drag tilts within (degrees below the horizon).
pub const PITCH_RANGE_DEG: (f32, f32) = (25.0, 85.0);
/// Middle-drag orbit: radians of yaw per pixel of horizontal drag.
const ORBIT_RAD_PER_PX: f32 = 0.006;
/// Middle-drag tilt: degrees of pitch per pixel of vertical drag.
const TILT_DEG_PER_PX: f32 = 0.15;
/// Vertical field of view.
const FOV_DEG: f32 = 32.0;
/// Yaw easing rate (1/s).
const YAW_EASE: f32 = 10.0;
/// Focus-height easing rate (1/s).
const FOCUS_EASE: f32 = 5.0;

/// Sky / haze colour: clear colour and distance fog share it so the far edge dissolves.
pub const PIXEL_WORLD_SKY: Color = Color::srgb(0.62, 0.71, 0.78);

/// Marker for the voxel-view camera (renders [`PIXEL_WORLD_RENDER_LAYER`] into the map RTT).
#[derive(Component, Clone, Copy, Default, bevy::render::extract_component::ExtractComponent)]
#[extract_app(bevy::render::RenderApp)]
pub struct PixelWorldCamera;

/// Marker for the voxel-view sun.
#[derive(Component)]
pub struct PixelWorldSun;

/// Where the voxel camera should look (the rendered camera eases to it). Writers: the Q / E and
/// middle-drag input systems in this module (one domain: voxel camera input).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct PixelWorldCameraRig {
    /// Radians; 0 = looking north, positive turns the view counter-clockwise.
    pub yaw: f32,
    /// Degrees below the horizon, within [`PITCH_RANGE_DEG`].
    pub pitch_deg: f32,
}

impl Default for PixelWorldCameraRig {
    fn default() -> Self {
        Self { yaw: 0.0, pitch_deg: PITCH_DEG }
    }
}

impl PixelWorldCameraRig {
    #[must_use]
    pub fn yaw_radians(self) -> f32 {
        self.yaw
    }

    /// Quarter turn from the nearest quarter (Q / E): +1 counter-clockwise, -1 clockwise.
    pub fn quarter_turn(&mut self, dir: f32) {
        let q = std::f32::consts::FRAC_PI_2;
        self.yaw = ((self.yaw / q).round() + dir.signum()) * q;
    }

    /// Middle-drag: orbit by the horizontal pixels, tilt by the vertical (drag up = steeper).
    pub fn drag(&mut self, delta_px: Vec2) {
        self.yaw -= delta_px.x * ORBIT_RAD_PER_PX;
        self.pitch_deg = (self.pitch_deg - delta_px.y * TILT_DEG_PER_PX).clamp(PITCH_RANGE_DEG.0, PITCH_RANGE_DEG.1);
    }
}

/// Screen-right and screen-up as tactical XY directions for a yaw (x east, y north).
#[must_use]
pub fn pixel_world_pan_axes(yaw: f32) -> (Vec2, Vec2) {
    let (s, c) = yaw.sin_cos();
    (Vec2::new(c, s), Vec2::new(-s, c))
}

/// Projection rendered last frame by [`PixelWorldCamera`] (written in PostUpdate before transform
/// propagation, read by picking in the next Update — the frame on screen).
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct PixelWorldCameraFrame {
    /// The camera rendered this frame (PixelWorld3D active and presentable).
    pub active: bool,
    pub eye: Vec3,
    pub rotation: Quat,
    pub tan_half_fov: f32,
    /// RTT width / height (the projection aspect).
    pub aspect: f32,
    /// Map fill rect the RTT is stretched over (logical px).
    pub screen_min: Vec2,
    pub screen_max: Vec2,
    /// Screen px per tile at the focus point (the clamped map zoom).
    pub px_per_tile: f32,
    /// Ground point the camera orbits (tactical XY) and its height.
    pub focus: Vec2,
    pub focus_height: f32,
    /// Tactical-XY bounds of the ground the screen corners see (at the focus height).
    pub ground_min: Vec2,
    pub ground_max: Vec2,
    /// Displayed yaw (eases toward the rig).
    pub yaw: f32,
    /// Displayed pitch below the horizon, radians (eases toward the rig).
    pub pitch: f32,
}

impl PixelWorldCameraFrame {
    /// World-space ray through a logical cursor position, or `None` outside the map rect.
    #[must_use]
    pub fn ray(&self, cursor: Vec2) -> Option<(Vec3, Vec3)> {
        if !self.active {
            return None;
        }
        let size = self.screen_max - self.screen_min;
        if size.x < 1.0 || size.y < 1.0 {
            return None;
        }
        let uv = (cursor - self.screen_min) / size;
        if !(0.0..=1.0).contains(&uv.x) || !(0.0..=1.0).contains(&uv.y) {
            return None;
        }
        let ndc = Vec2::new(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
        let dir_view = Vec3::new(
            ndc.x * self.tan_half_fov * self.aspect,
            ndc.y * self.tan_half_fov,
            -1.0,
        );
        Some((self.eye, (self.rotation * dir_view).normalize()))
    }

    /// World point → logical screen position over the map rect (`None` behind the camera).
    #[must_use]
    pub fn world_to_screen(&self, p: Vec3) -> Option<Vec2> {
        if !self.active {
            return None;
        }
        let v = self.rotation.inverse() * (p - self.eye);
        if v.z > -1e-3 {
            return None;
        }
        let ndc = Vec2::new(
            v.x / (-v.z * self.tan_half_fov * self.aspect),
            v.y / (-v.z * self.tan_half_fov),
        );
        let uv = Vec2::new((ndc.x + 1.0) * 0.5, (1.0 - ndc.y) * 0.5);
        Some(self.screen_min + uv * (self.screen_max - self.screen_min))
    }

    /// Cursor → tactical XY on the voxel surface.
    #[must_use]
    pub fn pick(&self, field: &PixelWorldTerrainField, cursor: Vec2) -> Option<Vec2> {
        let (o, d) = self.ray(cursor)?;
        field.ray_hit(o, d)
    }
}

/// Clamp a map zoom into the voxel view's range.
#[inline]
#[must_use]
pub fn clamp_pixel_world_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() {
        zoom.clamp(PIXEL_WORLD_ZOOM_RANGE.0, PIXEL_WORLD_ZOOM_RANGE.1)
    } else {
        PIXEL_WORLD_ZOOM_RANGE.0
    }
}

/// Q / E quarter turns (PixelWorld3D only). Runs in `MapCameraSystemSet::ApplyInput` before pan so
/// a pan in the same frame already uses the new axes.
pub fn pixel_world_rotate_input_system(
    mode: Option<Res<WorldPresentationMode>>,
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<crate::gui::InputBindings>,
    active_map_surface: Res<crate::gui::ActiveMapViewInput>,
    mut rig: ResMut<PixelWorldCameraRig>,
) {
    if !mode.is_some_and(|m| m.is_pixel_world()) {
        return;
    }
    if active_map_surface.blocks_main_world_map_camera_input() {
        return;
    }
    if keys.just_pressed(bindings.pixel_world_rotate_left) {
        rig.quarter_turn(1.0);
    }
    if keys.just_pressed(bindings.pixel_world_rotate_right) {
        rig.quarter_turn(-1.0);
    }
}

/// Middle-mouse drag orbits (left/right) and tilts (up/down) the voxel camera, smoothly (does not
/// pan — pan stays on right-drag / WASD).
pub fn pixel_world_mmb_orbit_system(
    mode: Option<Res<WorldPresentationMode>>,
    mouse_btn: Res<ButtonInput<MouseButton>>,
    input_frame: Res<crate::gui::InputFrame>,
    active_map_surface: Res<crate::gui::ActiveMapViewInput>,
    input_routing: Option<Res<crate::render::view_runtime::ViewInputRoutingState>>,
    mut rig: ResMut<PixelWorldCameraRig>,
) {
    if !mode.is_some_and(|m| m.is_pixel_world()) {
        return;
    }
    if active_map_surface.blocks_main_world_map_camera_input() {
        return;
    }
    if input_routing.is_some_and(|r| r.world_pointer_input_disabled()) {
        return;
    }
    if !mouse_btn.pressed(MouseButton::Middle) || input_frame.pointer_delta == Vec2::ZERO {
        return;
    }
    rig.drag(input_frame.pointer_delta);
}

/// Spawn the voxel camera + sun once the map RTT exists. Both start inactive / dark.
pub fn spawn_pixel_world_camera(
    mut commands: Commands,
    tex: Option<Res<SimulationMapTexture>>,
    existing: Query<(), With<PixelWorldCamera>>,
) {
    if !existing.is_empty() {
        return;
    }
    let Some(tex) = tex else {
        return;
    };
    if tex.0 == Handle::default() {
        return;
    }
    let layer = RenderLayers::layer(PIXEL_WORLD_RENDER_LAYER);
    commands.spawn((
        PixelWorldCamera,
        Camera3d::default(),
        Camera {
            order: 0,
            is_active: false,
            clear_color: ClearColorConfig::Custom(PIXEL_WORLD_SKY),
            ..default()
        },
        RenderTarget::from(tex.0.clone()),
        Projection::Perspective(PerspectiveProjection {
            fov: FOV_DEG.to_radians(),
            near: 0.5,
            far: 8000.0,
            ..default()
        }),
        Msaa::Off,
        // LGT-06: sole map/voxel policy → Bevy Tonemapping (CQ-57j).
        match crate::render::view_runtime::tonemap_hdr::PIXEL_WORLD_TONE_MAP_POLICY {
            crate::render::view_runtime::tonemap_hdr::ViewToneMapPolicy::DisplayReferredNone => {
                bevy::core_pipeline::tonemapping::Tonemapping::None
            }
            crate::render::view_runtime::tonemap_hdr::ViewToneMapPolicy::HdrFloatTarget => {
                bevy::core_pipeline::tonemapping::Tonemapping::TonyMcMapface
            }
        },
        layer.clone(),
        DistanceFog {
            color: PIXEL_WORLD_SKY,
            directional_light_color: Color::NONE,
            directional_light_exponent: 8.0,
            falloff: FogFalloff::Linear { start: 400.0, end: 1200.0 },
        },
        AmbientLight {
            color: Color::srgb(0.80, 0.86, 0.95),
            brightness: 300.0,
            affects_lightmapped_meshes: true,
        },
        Transform::from_xyz(0.0, 100.0, 100.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        PixelWorldSun,
        crate::render::weather_vfx::cloud_shade::CloudShadedSun,
        DirectionalLight {
            color: Color::srgb(1.0, 0.96, 0.88),
            // Default exposure (EV100 9.7): ~0.7 of albedo on a sunlit top face, ambient ~0.3.
            illuminance: 2_900.0,
            // Ground, trees and buildings cast and receive: relief (valley walls, voxel steps,
            // dam) reads from its shadows, not only from face shading.
            shadow_maps_enabled: true,
            ..default()
        },
        // Cascades over the voxel view's draw range (fog ends at 1200 display units).
        bevy::light::CascadeShadowConfigBuilder {
            num_cascades: 3,
            minimum_distance: 1.0,
            first_cascade_far_bound: 120.0,
            maximum_distance: 1_200.0,
            ..default()
        }
        .build(),
        // Mid-morning sun from the south-west, low enough (40 deg) that walls and steps throw
        // visible shadows; east and north faces fall into shade.
        Transform::from_rotation(Quat::from_euler(EulerRot::YXZ, (-35f32).to_radians(), (-40f32).to_radians(), 0.0)),
        layer,
    ));
}

/// Fit the voxel camera to the map pose and publish [`PixelWorldCameraFrame`].
///
/// PostUpdate, `SimulationViewportSyncSet::ApplyCameraProjection`, before transform propagation —
/// the same slot the top-down ortho fit uses, so both read the measured map fill of this frame.
#[allow(clippy::too_many_arguments)]
pub fn sync_pixel_world_camera(
    time: Res<Time>,
    base: Option<Res<State<BaseState>>>,
    mode: Option<Res<WorldPresentationMode>>,
    rig: Res<PixelWorldCameraRig>,
    desired: Option<Res<MapCameraDesiredRes>>,
    fill: Option<Res<SimulationMapViewport>>,
    tex: Option<Res<SimulationMapTexture>>,
    images: Res<Assets<Image>>,
    field: Res<PixelWorldTerrainField>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut frame: ResMut<PixelWorldCameraFrame>,
    mut cams: Query<
        (
            &mut Camera,
            &mut Transform,
            &mut GlobalTransform,
            &mut Projection,
            &mut RenderTarget,
            &mut DistanceFog,
        ),
        With<PixelWorldCamera>,
    >,
) {
    let Ok((mut camera, mut tf, mut global, mut proj, mut target, mut fog)) = cams.single_mut() else {
        frame.active = false;
        return;
    };
    let in_map_state = base
        .as_deref()
        .is_some_and(|s| matches!(s.get(), BaseState::Simulation | BaseState::Editor));
    let presentable = windows
        .single()
        .is_ok_and(|w| crate::render::primary_window_logical_presentable(w.width(), w.height()));
    let want = in_map_state && presentable && mode.as_deref().is_some_and(|m| m.is_pixel_world());
    let (Some(desired), Some(fill), Some(tex)) = (desired, fill, tex) else {
        camera.is_active = false;
        frame.active = false;
        return;
    };
    if !want || !field.is_ready() || tex.0 == Handle::default() {
        if camera.is_active {
            camera.is_active = false;
        }
        frame.active = false;
        return;
    }
    let bound = matches!(&*target, RenderTarget::Image(img) if img.handle == tex.0);
    if !bound {
        *target = RenderTarget::from(tex.0.clone());
    }
    camera.is_active = true;

    let tex_extent = simulation_map_texture_extent(tex.as_ref(), images.as_ref());
    let view_px = map_camera_rtt_view_pixels(fill.as_ref(), tex_extent);
    let zoom = clamp_pixel_world_zoom(desired.scale.x);
    let mut focus = desired.translation.truncate();
    // Debug pan for SITE-PAN-VERIFY. Unset in normal play.
    if std::env::var_os("RUST_ENGINE_SITE_PAN").is_some() {
        let t = time.elapsed_secs();
        focus += Vec2::new((t * 0.7).sin() * 48.0, (t * 0.45).cos() * 32.0);
    }

    // Yaw eases toward the rig along the short way round; pitch eases at the same rate.
    let target_yaw = rig.yaw_radians();
    let dt = time.delta_secs().clamp(0.0, 0.1);
    let first = !frame.active;
    let yaw = if first {
        target_yaw
    } else {
        let mut d = (target_yaw - frame.yaw).rem_euclid(std::f32::consts::TAU);
        if d > std::f32::consts::PI {
            d -= std::f32::consts::TAU;
        }
        let step = d * (1.0 - (-YAW_EASE * dt).exp());
        if d.abs() < 1e-3 { target_yaw } else { frame.yaw + step }
    };
    let target_pitch = rig.pitch_deg.clamp(PITCH_RANGE_DEG.0, PITCH_RANGE_DEG.1).to_radians();
    let pitch = if first || frame.pitch <= 0.0 {
        target_pitch
    } else {
        frame.pitch + (target_pitch - frame.pitch) * (1.0 - (-YAW_EASE * dt).exp())
    };

    // Focus height: mean surface over a small cross around the focus, eased.
    let view_h_tiles = view_px.y.max(1.0) / zoom;
    let spread = (view_h_tiles * 0.08).max(1.0);
    let mut sum = 0.0;
    let mut cnt = 0.0;
    for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        if let Some(h) = field.surface_at(focus + Vec2::new(dx, dy) * spread) {
            sum += h;
            cnt += 1.0;
        }
    }
    let sampled = if cnt > 0.0 { sum / cnt } else { field.min_h };
    let focus_height = if first {
        sampled
    } else {
        frame.focus_height + (sampled - frame.focus_height) * (1.0 - (-FOCUS_EASE * dt).exp())
    };

    let tan_half_fov = (FOV_DEG.to_radians() * 0.5).tan();
    let distance = view_h_tiles / (2.0 * tan_half_fov);
    let (_, up_axis) = pixel_world_pan_axes(yaw);
    let forward = Vec3::new(up_axis.x, 0.0, -up_axis.y);
    let focus3 = tile_to_world3(focus, focus_height);
    let eye = focus3 - forward * (distance * pitch.cos()) + Vec3::Y * (distance * pitch.sin());
    *tf = Transform::from_translation(eye).looking_at(focus3, Vec3::Y);
    // Root entity: write the global pose too, so the frame rendered is the one recorded below
    // whatever order this runs in relative to transform propagation.
    *global = GlobalTransform::from(*tf);

    if let Projection::Perspective(p) = proj.as_mut() {
        p.fov = FOV_DEG.to_radians();
        p.near = (distance * 0.01).clamp(0.2, 5.0);
        p.far = distance * 6.0 + 600.0;
    }
    // The top screen edge meets the ground ~1.35 focus distances out; haze starts past it.
    fog.falloff = FogFalloff::Linear {
        start: distance * 1.5,
        end: distance * 4.0 + 200.0,
    };

    let aspect = (tex_extent.x / tex_extent.y.max(1.0)).max(1e-3);
    let mut next = PixelWorldCameraFrame {
        active: true,
        eye,
        rotation: tf.rotation,
        tan_half_fov,
        aspect,
        screen_min: fill.min,
        screen_max: fill.max,
        px_per_tile: zoom,
        focus,
        focus_height,
        ground_min: focus,
        ground_max: focus,
        yaw,
        pitch,
    };
    // Ground footprint: the four screen-corner rays against the focus-height plane.
    let (mut lo, mut hi) = (focus, focus);
    for c in [next.screen_min, Vec2::new(next.screen_max.x, next.screen_min.y), next.screen_max, Vec2::new(next.screen_min.x, next.screen_max.y)] {
        let Some((o, d)) = next.ray(c) else {
            continue;
        };
        // Pitch exceeds half the FOV, so every corner ray descends; cap the reach anyway.
        let t = if d.y < -1e-3 { ((o.y - focus_height) / -d.y).min(distance * 8.0) } else { distance * 8.0 };
        let p = o + d * t;
        let xy = Vec2::new(p.x, -p.z);
        lo = lo.min(xy);
        hi = hi.max(xy);
    }
    next.ground_min = lo;
    next.ground_max = hi;
    *frame = next;
}

/// Voxel sun / sky for one instant of the sim day (pure; see [`voxel_day_pose`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoxelDayPose {
    pub sun_rotation: Quat,
    pub sun_illuminance: f32,
    pub sun_color: Color,
    pub ambient_brightness: f32,
    pub sky: Color,
}

/// Highest sun elevation at noon (degrees).
const NOON_ELEVATION_DEG: f32 = 62.0;
/// The light never drops below this elevation: at night it is the moon (dim, blue).
const MIN_LIGHT_ELEVATION_DEG: f32 = 12.0;
const NIGHT_SKY: Color = Color::srgb(0.07, 0.09, 0.15);
/// Half-width of the civil-twilight band in `sin(sun phase)`: sin(15 deg), i.e. +-1 h of clock
/// time around sunset (18:00) and sunrise (06:00).
const TWILIGHT_SIN: f32 = 0.258_819;
/// Moonlight (sRGB) and illuminance once twilight is over.
const MOON_RGB: [f32; 3] = [0.62, 0.72, 1.0];
const MOON_LUX: f32 = 260.0;

fn smoothstep01(x: f32) -> f32 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Sun pose from the game clock shared with the HUD and tactical map
/// ([`crate::systems::sim_control::SimDayClock`] / `daylight_at`):
/// noon at 12:00, midnight at 00:00. The sun rises in the east, crosses the south and sets in the west,
/// so shadows sweep across the valley; at night a low dim moon keeps the ground readable.
#[must_use]
pub fn voxel_day_pose(time_of_day: f64) -> VoxelDayPose {
    use crate::gui::tactical::sim_map_rtt::{daylight_at, sun_phase_at};
    let phase = sun_phase_at(time_of_day) as f32;
    let daylight = daylight_at(time_of_day);
    // sin(phase) > 0 is day (noon at phase 0.25). Sun elevation follows it; azimuth sweeps
    // east (sunrise, phase 0) -> south (noon) -> west (sunset, phase 0.5).
    let s = (phase * std::f32::consts::TAU).sin();
    let day = s.max(0.0);
    // Civil-twilight band: sun weight 1 above +-TWILIGHT_SIN, 0 below, smoothstep across sunset /
    // sunrise, so light colour, illuminance and direction never jump.
    let sun_w = smoothstep01((s + TWILIGHT_SIN) / (2.0 * TWILIGHT_SIN));
    let elevation = (NOON_ELEVATION_DEG * day).max(MIN_LIGHT_ELEVATION_DEG);
    // Sun: 90 deg (east) -> 180 (south) -> 270 (west) across the day. The moon crosses the night on
    // the same path, half a day behind (sun azimuth - 180). In the twilight band the light swings
    // from one to the other forwards (through north): + after noon (dusk), - after midnight (dawn);
    // at midnight +-180 coincide (mod 360), at noon the term is 0, so the azimuth is continuous.
    let swing = if (0.25..0.75).contains(&phase) { 180.0 } else { -180.0 };
    let azimuth = 90.0 + 360.0 * phase + swing * (1.0 - sun_w);
    // Bevy light shines along its -Z: yaw to the azimuth, pitch down by the elevation.
    let sun_rotation = Quat::from_euler(
        EulerRot::YXZ,
        (180.0 - azimuth).to_radians(),
        (-elevation).to_radians(),
        0.0,
    );
    // Warm and low at dawn/dusk, white at noon; dim blue moonlight at night.
    let warm = 1.0 - day;
    let sun_rgb = [1.0, 0.96 - 0.22 * warm, 0.88 - 0.38 * warm];
    let [r, g, b]: [f32; 3] = std::array::from_fn(|i| MOON_RGB[i] + (sun_rgb[i] - MOON_RGB[i]) * sun_w);
    let sun_color = Color::srgb(r, g, b);
    // Eased rise (finite slope at the horizon, unlike sqrt) to the same 3200 lx at noon.
    let sun_lux = 600.0 + 2_600.0 * (1.0 - (1.0 - day) * (1.0 - day));
    let sun_illuminance = MOON_LUX + (sun_lux - MOON_LUX) * sun_w;
    let ambient_brightness = 70.0 + 230.0 * daylight;
    let sky = NIGHT_SKY.mix(&PIXEL_WORLD_SKY, daylight);
    VoxelDayPose { sun_rotation, sun_illuminance, sun_color, ambient_brightness, sky }
}

/// Drive the voxel sun, ambient and sky from the sim day clock (render reads sim time only).
pub fn sync_pixel_world_day_cycle(
    scene: Option<Res<crate::engine::test_harness::ActiveTestScene>>,
    studio: Option<Res<crate::scenario::studio_plot::StudioPlotScene>>,
    day_clock: Option<Res<crate::systems::sim_control::SimDayClock>>,
    mut sun: Query<(&mut Transform, &mut DirectionalLight), With<PixelWorldSun>>,
    mut cam: Query<(&mut Camera, &mut AmbientLight, &mut DistanceFog), With<PixelWorldCamera>>,
) {
    let pose = voxel_day_pose(day_clock.as_deref().map_or(0.5, |c| c.time_of_day()));
    let level = if crate::scenario::studio_plot::studio_plot_active(scene) {
        studio.as_deref().map_or(1.0, |plot| plot.illumination())
    } else { 1.0 };
    for (mut tf, mut light) in &mut sun {
        tf.rotation = pose.sun_rotation;
        light.illuminance = pose.sun_illuminance * level;
        light.color = pose.sun_color;
        if super::site_diag::shadows_disabled() {
            light.shadow_maps_enabled = false;
        }
    }
    for (mut camera, mut ambient, mut fog) in &mut cam {
        camera.clear_color = ClearColorConfig::Custom(pose.sky);
        ambient.brightness = pose.ambient_brightness * level;
        fog.color = pose.sky;
    }
}

#[cfg(test)]
mod day_cycle_tests {
    use super::*;
    use crate::systems::sim_control::SimDayClock;

    fn light_dir(p: &VoxelDayPose) -> Vec3 {
        p.sun_rotation * Vec3::NEG_Z
    }

    /// Time of day for a clock reading in hours.
    fn at(hours: f64) -> f64 {
        hours / 24.0
    }

    #[test]
    fn noon_is_high_and_bright_midnight_is_dim_moon() {
        let noon = voxel_day_pose(at(12.0));
        let night = voxel_day_pose(at(0.0));
        assert!(light_dir(&noon).y < -0.8, "noon sun shines steeply down: {:?}", light_dir(&noon));
        assert!(noon.sun_illuminance > 3.0 * night.sun_illuminance);
        assert!(noon.ambient_brightness > night.ambient_brightness);
        assert!(light_dir(&night).y < 0.0, "the moon still lights the ground from above");
    }

    #[test]
    fn sun_moves_east_to_west_through_the_day() {
        let morning = light_dir(&voxel_day_pose(at(7.5)));
        let evening = light_dir(&voxel_day_pose(at(16.5)));
        // Morning sun is in the east, so its light travels west (-X); evening the reverse.
        assert!(morning.x < -0.3, "morning light {morning:?}");
        assert!(evening.x > 0.3, "evening light {evening:?}");
    }

    fn rgb(p: &VoxelDayPose) -> [f32; 3] {
        let c = p.sun_color.to_srgba();
        [c.red, c.green, c.blue]
    }

    fn assert_continuous_at(hours: f64) {
        let before = voxel_day_pose(at(hours - 1.0 / 60.0));
        let after = voxel_day_pose(at(hours + 1.0 / 60.0));
        // Two clock minutes move the ~430 lx twilight light by well under 10 % (old model: 600 -> 260).
        assert!(
            (before.sun_illuminance - after.sun_illuminance).abs() < 40.0,
            "{hours} h: {} lx -> {} lx",
            before.sun_illuminance,
            after.sun_illuminance
        );
        for (a, b) in rgb(&before).into_iter().zip(rgb(&after)) {
            assert!((a - b).abs() < 0.02, "{hours} h colour {:?} -> {:?}", rgb(&before), rgb(&after));
        }
        assert!(light_dir(&before).angle_between(light_dir(&after)) < 6f32.to_radians(), "{hours} h direction");
    }

    /// The Studio's Dusk shot (17:00) is low warm sun, clearly brighter than 22:00 night.
    #[test]
    fn studio_dusk_hour_is_golden_not_night() {
        let dusk = voxel_day_pose(at(17.0));
        let night = voxel_day_pose(at(22.0));
        assert!(dusk.sun_illuminance > 4.0 * night.sun_illuminance, "{} vs {}", dusk.sun_illuminance, night.sun_illuminance);
        assert!(dusk.ambient_brightness > night.ambient_brightness);
        let c = dusk.sun_color.to_srgba();
        assert!(c.red > c.blue, "dusk light is warm: {c:?}");
    }

    #[test]
    fn sunset_and_sunrise_blend_without_a_jump() {
        assert_continuous_at(18.0);
        assert_continuous_at(6.0);
    }

    #[test]
    fn no_light_discontinuity_anywhere_in_the_day() {
        let mut prev = voxel_day_pose(at(0.0));
        for minute in 1..=24 * 60 {
            let pose = voxel_day_pose(at(f64::from(minute) / 60.0));
            assert!((pose.sun_illuminance - prev.sun_illuminance).abs() < 40.0, "minute {minute}");
            for (a, b) in rgb(&pose).into_iter().zip(rgb(&prev)) {
                assert!((a - b).abs() < 0.02, "minute {minute} colour");
            }
            assert!(light_dir(&pose).angle_between(light_dir(&prev)) < 4f32.to_radians(), "minute {minute} dir");
            assert!(light_dir(&pose).y < 0.0, "minute {minute}: light always from above");
            prev = pose;
        }
    }

    #[test]
    fn dusk_and_dawn_are_warm_twilight_not_moonlight() {
        let night = voxel_day_pose(at(22.0));
        let night_rb = rgb(&night)[0] / rgb(&night)[2];
        for hours in [18.0, 6.0] {
            let twilight = voxel_day_pose(at(hours));
            assert!(
                twilight.sun_illuminance >= 1.5 * night.sun_illuminance,
                "{hours} h: {} lx vs 22:00 {} lx",
                twilight.sun_illuminance,
                night.sun_illuminance
            );
            let c = rgb(&twilight);
            assert!(c[0] / c[2] > night_rb + 0.2, "{hours} h is warmer: {c:?} vs {:?}", rgb(&night));
        }
        let (dusk, dawn) = (voxel_day_pose(at(18.0)), voxel_day_pose(at(6.0)));
        assert!((dusk.sun_illuminance - dawn.sun_illuminance).abs() < 1.0, "06:00 mirrors 18:00");
        assert!((light_dir(&dusk).y - light_dir(&dawn).y).abs() < 1e-3);
    }

    #[test]
    fn sun_follows_the_hud_clock_at_any_day_length() {
        use crate::gui::hud::format_sim_tick_line;
        use crate::gui::tactical::sim_map_rtt::sim_map_daylight_factor;
        for len in [1_200_u64, 7_200, 86_400] {
            // 4 h of clock time after the 08:00 start is noon, whatever the day length.
            let noon = SimDayClock::at(len * 1_000_000 / 6, len);
            assert!(format_sim_tick_line(noon.clock_secs(), false, 1.0).starts_with("Day 1 12:00"), "{len}");
            assert!(sim_map_daylight_factor(&noon) > 0.99, "noon is full daylight ({len})");
            let midnight = SimDayClock::at(len * 1_000_000 * 2 / 3, len);
            assert!(format_sim_tick_line(midnight.clock_secs(), false, 1.0).starts_with("Day 2 00:00"));
            assert!(sim_map_daylight_factor(&midnight) < 0.01, "midnight is dark ({len})");
        }
        let start = SimDayClock::at(0, 7_200);
        assert!(format_sim_tick_line(start.clock_secs(), false, 1.0).starts_with("Day 1 08:00"));
        assert!(sim_map_daylight_factor(&start) > 0.7, "a run opens in daylight");
    }

    #[test]
    fn changing_day_length_keeps_the_time_of_day() {
        let mut clock = SimDayClock::at(0, 7_200);
        clock.advance(1_800_000_000, 7_200); // 30 min of a 2 h day: 08:00 + 6 h = 14:00
        let before = clock.time_of_day();
        assert!((before - 14.0 / 24.0).abs() < 1e-9);
        clock.advance(1_800_000_000, 86_400);
        assert!((clock.time_of_day() - before).abs() < 1e-9, "no jump on change");
        clock.advance(1_800_000_000 + 3_600_000_000, 86_400); // one more sim hour on a 24 h day
        assert!((clock.time_of_day() - 15.0 / 24.0).abs() < 1e-9);
    }
}
