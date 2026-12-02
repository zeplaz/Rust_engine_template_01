//! Minimap window chrome (play UI): shows and places the minimap panel, lays out its title bar and
//! resize grip, binds the GPU minimap texture into the image node, then runs the pointer handler
//! (drag, tap-to-jump, resize) and the tactical viewport frame.
//!
//! The chrome entities are spawned (Hidden) by `gui::in_game_hud`; size/position authority is
//! [`MinimapShellState`]. Moved out of `simulation_shell_phase2.rs` on 2026-11-30 — these systems
//! had been unregistered since the egui drop (`bd679150`), which left the minimap invisible.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::engine::states::BaseState;
use crate::gui::MinimapShellState;
use crate::render::minimap_compositor::{MinimapCompositorState, MinimapRenderTargetRegistry};
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

/// Bevy stroke padding around egui minimap texture (F-09 ≤2px target).
pub const MINIMAP_CHROME_STROKE_PAD_PX: f32 = 1.0;

#[derive(Component)]
pub struct MinimapChromeRoot;

/// GPU minimap texture host under [`MinimapChromeRoot`] (UX-E01 M1).
#[derive(Component)]
pub struct MinimapGpuImageNode;

/// Body-rect clip around [`MinimapGpuImageNode`]: the image rotates with the camera inside it.
#[derive(Component)]
pub struct MinimapBodyClip;

/// Clockwise UI rotation (radians) that turns the north-up minimap so the 3D camera's forward
/// (`yaw`, see `pixel_world_pan_axes`) points up.
#[must_use]
pub fn minimap_rotation_for_yaw(yaw: f32) -> f32 {
    let (_, fwd) = crate::render::pixel_world::pixel_world_pan_axes(yaw);
    // North-up screen (y down): world (x, y) -> (x, -y). Rotate that forward onto screen up.
    let f = Vec2::new(fwd.x, -fwd.y);
    let up = Vec2::new(0.0, -1.0);
    f.angle_to(up)
}

/// Shrink that keeps a square map rotated by `rotation` wholly inside the (square) body.
#[must_use]
pub fn minimap_fit_scale(rotation: f32) -> f32 {
    let (s, c) = rotation.sin_cos();
    1.0 / (s.abs() + c.abs()).max(1.0)
}

/// UI transform of the painted map: mirror the texture north-up (rows run south → north), rotate
/// by `rotation` (clockwise radians) and shrink so the whole rotated map stays in the body.
#[must_use]
pub fn minimap_image_transform(rotation: f32) -> UiTransform {
    let k = minimap_fit_scale(rotation);
    UiTransform { scale: Vec2::new(k, -k), rotation: Rot2::radians(rotation), ..UiTransform::IDENTITY }
}

/// Map a screen point on the minimap body to the unrotated, unmirrored image rect (where the
/// world → minimap mapping applies).
#[must_use]
pub fn minimap_display_to_image(shell: &MinimapShellState, image_rect: Rect, p: Vec2) -> Vec2 {
    image_rect.center() + minimap_display_vec_to_image(shell, p - image_rect.center())
}

/// [`minimap_display_to_image`] for a screen vector (drag delta).
#[must_use]
pub fn minimap_display_vec_to_image(shell: &MinimapShellState, v: Vec2) -> Vec2 {
    let r = Rot2::radians(-shell.display_rotation) * v / minimap_fit_scale(shell.display_rotation);
    Vec2::new(r.x, -r.y)
}

/// Title bar of the GPU minimap window (drag-grab strip; mirrors the egui `Minimap` window header).
/// MINIMAP-WIDGET-IMPL-001 chrome — positioned by [`sync_minimap_chrome_layout_system`].
#[derive(Component)]
pub struct MinimapChromeTitleBar;

/// Title caption text inside [`MinimapChromeTitleBar`].
#[derive(Component)]
pub struct MinimapChromeTitleText;

/// Title-bar buttons: fit the whole map, minimize to the title bar, close (reopen from the ops strip
/// MAP button).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MinimapTitleButton {
    Fit,
    Minimize,
    Close,
}

/// Label text inside a [`MinimapTitleButton`] (minimize shows – / + by state).
#[derive(Component)]
pub struct MinimapTitleButtonLabel;

/// Registers the minimap window systems (Simulation only; chained so layout → image → pointer → frame
/// see one consistent [`MinimapShellState`] per frame).
pub struct MinimapWindowPlugin;

impl Plugin for MinimapWindowPlugin {
    fn build(&self, app: &mut App) {
        use super::minimap_bevy_interaction as mm;
        use crate::gui::tactical::map_camera::MapCameraSystemSet;
        app.init_resource::<mm::MinimapBevyPointerState>()
            .add_systems(
                Update,
                (
                    mm::minimap_bevy_active_input_system.before(MapCameraSystemSet::ApplyInput),
                    mm::minimap_bevy_scroll_zoom_system.after(MapCameraSystemSet::ApplyInput),
                    mm::pin_minimap_centered_fit_system,
                )
                    .run_if(crate::gui::ui_gates::in_simulation_or_editor),
            )
            .add_systems(
                Update,
                (minimap_title_button_click_system, mm::minimap_resize_cursor_system)
                    .run_if(in_state(BaseState::Simulation)),
            )
            .add_systems(
            PostUpdate,
            (
                sync_minimap_chrome_root_system,
                sync_minimap_chrome_layout_system,
                sync_minimap_gpu_image_node_system,
                super::minimap_bevy_interaction::minimap_bevy_pointer_system,
                super::minimap_bevy_interaction::sync_minimap_viewport_frame_overlay_system,
                super::minimap_markers::sync_minimap_marker_nodes_system,
            )
                .chain()
                .run_if(in_state(BaseState::Simulation)),
        );
    }
}

fn sync_minimap_gpu_image_node_system(
    registry: Res<MinimapRenderTargetRegistry>,
    fallback: Res<crate::render::TileWorldFallbackState>,
    mut shell: ResMut<MinimapShellState>,
    mut compositor: ResMut<MinimapCompositorState>,
    map_views: Res<crate::gui::MapViewInstances>,
    params: Res<WorldGenParams>,
    camera: Option<Res<crate::render::pixel_world::PixelWorldCameraFrame>>,
    mut clip_q: Query<&mut Node, (With<MinimapBodyClip>, Without<MinimapGpuImageNode>)>,
    mut gpu_q: Query<
        (&mut Node, &mut Visibility, &mut bevy::ui::widget::ImageNode, &mut UiTransform),
        (With<MinimapGpuImageNode>, Without<MinimapBodyClip>),
    >,
) {
    let Ok((mut node, mut vis, mut image, mut xform)) = gpu_q.single_mut() else {
        return;
    };
    // Turn with the 3D camera (voxel view); north-up otherwise.
    shell.display_rotation = camera.as_deref().filter(|c| c.active).map_or(0.0, |c| minimap_rotation_for_yaw(c.yaw));
    let want = minimap_image_transform(shell.display_rotation);
    if *xform != want {
        *xform = want;
    }
    if shell.minimized {
        *vis = Visibility::Hidden;
        return;
    }
    let display = crate::gui::map_view::resolve_minimap_bevy_display_handle(
        &shell,
        &fallback,
        &registry,
        compositor.stamp,
    );
    if display == Handle::default() {
        *vis = Visibility::Hidden;
        compositor.dual_minimap_present = false;
        return;
    }
    let using_gpu_rt =
        display == registry.committed_image && compositor.stamp > 0;
    *vis = Visibility::Visible;
    let mm = &map_views.minimap;
    let panel = shell
        .last_body_rect
        .map(|r| Vec2::new(r.width().max(1.0), r.height().max(1.0)))
        .unwrap_or(mm.viewport_size);
    let tex_extent = crate::gui::map_view::minimap_bevy_display_texel_extent(
        &shell,
        &registry,
        compositor.stamp,
        &params,
    );
    let tex_w = tex_extent.x;
    let tex_h = tex_extent.y;
    let crop = if using_gpu_rt
        && crate::gui::map_presentation_fit::minimap_gpu_presentation_uses_crop(mm.follow_mode)
    {
        crate::gui::map_presentation_fit::minimap_gpu_texture_pixel_rect_from_world(
            mm.camera_center,
            mm.zoom,
            params.width.max(1),
            params.height.max(1),
            tex_w,
            tex_h,
            panel,
        )
    } else {
        bevy::math::Rect {
            min: Vec2::ZERO,
            max: Vec2::new(tex_w as f32, tex_h as f32),
        }
    };
    *image = bevy::ui::widget::ImageNode {
        rect: Some(crop),
        ..bevy::ui::widget::ImageNode::from(display)
    };

    let pad = MINIMAP_CHROME_STROKE_PAD_PX;
    // The clip sits on the body rect; the image fills it (then mirrors / rotates about its centre).
    node.position_type = PositionType::Absolute;
    node.left = Val::Px(0.0);
    node.top = Val::Px(0.0);
    node.width = Val::Percent(100.0);
    node.height = Val::Percent(100.0);
    if let (Ok(mut clip), Some(content), Some(body)) = (clip_q.single_mut(), shell.last_window_rect, shell.last_body_rect) {
        let root_origin = bevy::prelude::Vec2::new(content.min.x - pad, content.min.y - pad);
        clip.position_type = PositionType::Absolute;
        clip.left = Val::Px(body.min.x - root_origin.x);
        clip.top = Val::Px(body.min.y - root_origin.y);
        clip.width = Val::Px(body.width().max(1.0));
        clip.height = Val::Px(body.height().max(1.0));
        // Image fills exactly the body rect (before its transform) — the painted-image rect.
        shell.last_image_rect = Some(body);
    }
    compositor.dual_minimap_present = false;
}

fn sync_minimap_chrome_root_system(
    mut minimap: ResMut<MinimapShellState>,
    win: Query<&Window, With<PrimaryWindow>>,
    mut q: Query<(&mut Node, &mut Visibility), With<MinimapChromeRoot>>,
) {
    let Ok((mut node, mut vis)) = q.single_mut() else {
        return;
    };
    let window = win.single().ok();
    if !minimap.visible {
        *vis = Visibility::Hidden;
        return;
    }
    // Minimized keeps the window on screen as its title bar (layout returns a title-height window).
    // MINIMAP-SIZE-AUTHORITY-001: the panel CONTENT logical size is owned by
    // `resolve_minimap_panel_viewport` (mirrored into `panel_viewport_suggestion_logical_size` and
    // applied to `viewport_size`). The chrome lays out INWARD from that content size — we must never
    // feed the outer (content + stroke pad) box back as the next content rect. The old code read
    // `last_window_rect` (which the removed `apply_chrome_outer_rect` set to the OUTER box) as
    // `content`, then re-added `pad*2` every frame → a +2px/frame ratchet that never settled.
    let origin = match minimap.panel_screen_origin {
        Some(o) => o,
        None => {
            let Some(content) = window.map(|w| {
                crate::gui::simulation_minimap_bootstrap_rect(
                    w.width(),
                    w.height(),
                    minimap.viewport_size,
                )
            }) else {
                *vis = Visibility::Hidden;
                return;
            };
            // Seed the persistent drag origin once, then fall through using `viewport_size`.
            minimap.panel_screen_origin = Some(Vec2::new(content.min.x, content.min.y));
            Vec2::new(content.min.x, content.min.y)
        }
    };
    // CONTENT rect = origin + window size for the square body (`sync_layout_rects_from_panel_origin`
    // writes window / title / body rects as the CONTENT box, not the outer stroke box, so the
    // next-frame read is stable).
    minimap.sync_layout_rects_from_panel_origin();
    let content = minimap
        .last_window_rect
        .unwrap_or_else(|| bevy::prelude::Rect::from_corners(bevy::prelude::Vec2::new(origin.x, origin.y), bevy::prelude::Vec2::new(origin.x, origin.y) + bevy::prelude::Vec2::new(minimap.viewport_size.x, minimap.viewport_size.y),));
    *vis = Visibility::Visible;
    // Layout rects and cursor_position share logical client pixels (see `minimap_window_logical_size`).
    let pad = MINIMAP_CHROME_STROKE_PAD_PX;
    let min_x = content.min.x - pad;
    let min_y = content.min.y - pad;
    let w_px = content.width() + pad * 2.0;
    let h_px = content.height() + pad * 2.0;
    node.left = Val::Px(min_x);
    node.top = Val::Px(min_y);
    node.width = Val::Px(w_px);
    node.height = Val::Px(h_px);
    minimap.sync_panel_viewport_suggestion_from_layout();
}

/// Position the title bar inside the chrome root from the shell's `title_bar_rect`, so the visible
/// bar lines up with the pointer hit-test rect. Never resizes the panel.
fn sync_minimap_chrome_layout_system(
    minimap: Res<MinimapShellState>,
    mut title_q: Query<&mut Node, With<MinimapChromeTitleBar>>,
    mut labels: Query<(&ChildOf, &mut Text), With<MinimapTitleButtonLabel>>,
    buttons: Query<&MinimapTitleButton>,
) {
    let Some(content) = minimap.last_window_rect else {
        return;
    };
    let pad = MINIMAP_CHROME_STROKE_PAD_PX;
    // Chrome root top-left in screen space (the outer stroke box).
    let root_origin = bevy::prelude::Vec2::new(content.min.x - pad, content.min.y - pad);
    if let (Ok(mut title), Some(bar)) = (title_q.single_mut(), minimap.title_bar_rect) {
        title.position_type = PositionType::Absolute;
        title.left = Val::Px(bar.min.x - root_origin.x);
        title.top = Val::Px(bar.min.y - root_origin.y);
        title.width = Val::Px(bar.width().max(1.0));
        title.height = Val::Px(bar.height().max(1.0));
    }
    let minimize_label = if minimap.minimized { "+" } else { "–" };
    for (parent, mut text) in &mut labels {
        if buttons.get(parent.parent()) == Ok(&MinimapTitleButton::Minimize) && text.0 != minimize_label {
            text.0 = minimize_label.to_string();
        }
    }
}

/// Title-bar buttons: Fit = whole map, follow camera; Minimize toggles title-bar-only; Close hides the
/// window (the ops strip MAP button reopens it).
fn minimap_title_button_click_system(
    buttons: Query<(&crate::gui::DeprecatedInteraction, &MinimapTitleButton), Changed<crate::gui::DeprecatedInteraction>>,
    mut shell: ResMut<MinimapShellState>,
    mut map_views: ResMut<crate::gui::MapViewInstances>,
    params: Res<WorldGenParams>,
) {
    for (interaction, button) in &buttons {
        if *interaction != crate::gui::DeprecatedInteraction::Pressed {
            continue;
        }
        match button {
            MinimapTitleButton::Fit => {
                let mm = &mut map_views.minimap;
                mm.follow_mode = crate::gui::MinimapFollowMode::FollowCamera;
                let panel = shell
                    .last_body_rect
                    .map(|r| Vec2::new(r.width(), r.height()))
                    .unwrap_or(shell.viewport_size);
                let zoom = crate::gui::map_fit_zoom_for_panel(
                    panel,
                    params.width.max(1) as f32,
                    params.height.max(1) as f32,
                    0.92,
                );
                mm.zoom = zoom;
                mm.zoom_target = zoom;
                mm.camera_center = Vec2::new(params.width as f32 * 0.5, params.height as f32 * 0.5);
                mm.bump_revision();
                shell.last_fit_body_size = panel;
            }
            MinimapTitleButton::Minimize => {
                shell.minimized = !shell.minimized;
                shell.sync_layout_rects_from_panel_origin();
                shell.sync_panel_viewport_suggestion_from_layout();
            }
            MinimapTitleButton::Close => {
                shell.visible = false;
                shell.sync_panel_viewport_suggestion_from_layout();
            }
        }
    }
}

#[cfg(test)]
mod display_transform_tests {
    use super::*;

    fn shell(rot: f32) -> MinimapShellState {
        MinimapShellState { display_rotation: rot, ..Default::default() }
    }

    /// Camera looking north: north-up, no rotation (texture rows mirrored so +Y is up).
    #[test]
    fn yaw_zero_is_north_up() {
        assert!(minimap_rotation_for_yaw(0.0).abs() < 1e-5);
        let rect = Rect::new(0.0, 0.0, 200.0, 200.0);
        // A click above centre on screen is north (+Y) = lower texture row... i.e. image y > centre
        // before the mirror: the mirror maps screen-up to image-down.
        let p = minimap_display_to_image(&shell(0.0), rect, Vec2::new(100.0, 50.0));
        assert!((p - Vec2::new(100.0, 150.0)).length() < 1e-3, "{p:?}");
    }

    /// The camera's forward always ends up pointing up on the minimap, any yaw.
    #[test]
    fn camera_forward_points_up_for_any_yaw() {
        for k in 0..16 {
            let yaw = k as f32 * std::f32::consts::TAU / 16.0;
            let rot = minimap_rotation_for_yaw(yaw);
            let (_, fwd) = crate::render::pixel_world::pixel_world_pan_axes(yaw);
            // World forward -> image px (y down, rows by +Y) -> mirror -> rotate (clockwise).
            let img = Vec2::new(fwd.x, fwd.y);
            let shown = Rot2::radians(rot) * Vec2::new(img.x, -img.y);
            assert!((shown.normalize() - Vec2::new(0.0, -1.0)).length() < 1e-4, "yaw {yaw}: {shown:?}");
            // Inverse: a screen point straight up of centre maps back along +forward.
            let rect = Rect::new(0.0, 0.0, 200.0, 200.0);
            let back = minimap_display_to_image(&shell(rot), rect, Vec2::new(100.0, 60.0)) - rect.center();
            assert!((back.normalize() - img).length() < 1e-3, "yaw {yaw}: {back:?}");
        }
    }

    #[test]
    fn rotated_map_fits_inside_the_body() {
        assert!((minimap_fit_scale(0.0) - 1.0).abs() < 1e-6);
        let k = minimap_fit_scale(std::f32::consts::FRAC_PI_4);
        assert!((k - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-4, "{k}");
    }
}
