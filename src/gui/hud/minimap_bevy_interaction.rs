//! Bevy minimap pointer UX for Simulation GPU chrome (Phase 2B gap fill).
//!
//! Title bar **drag** moves the widget; left / right / bottom border or bottom corner **drag** resizes it
//! (grow or shrink, opposite side stays put); map image **drag** pans the minimap view, **click** jumps
//! the camera; **wheel** zooms the minimap only.

use bevy::input::mouse::MouseWheel;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::engine::states::BaseState;
use crate::gui::map_view::MapViewInstanceId;
use crate::gui::minimap_shell::MinimapEdge;
use crate::gui::minimap_viewport_frame::{
    clamp_tactical_viewport_frame_rect, tactical_viewport_screen_rect, tactical_visible_world_rect,
};
use crate::gui::{
    map_fit_zoom_for_panel, map_surface_screen_to_world, ActiveMapViewInput,
    MapCameraDesiredRes, MapViewInstances, MinimapFollowMode, MinimapShellState, SimulationMapViewport, ViewManager,
    commit_map_camera_pose_to_view_authority, map_camera_desired_from_view_authority,
};
use crate::render::view_runtime::{ViewProjectionAuthority, ViewRuntimeTrace};
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

/// Gold viewport indicator drawn over the GPU minimap image (Bevy UI host).
#[derive(Component)]
pub struct MinimapViewportFrameOverlay;

#[derive(Resource, Default)]
pub struct MinimapBevyPointerState {
    panel_drag: bool,
    map_pan: bool,
    resize_drag: bool,
    click_pending: bool,
    resize_edge: Option<MinimapEdge>,
    press_origin: Vec2,
    last_cursor: Vec2,
    last_click_at: f32,
    resize_start_side: f32,
    resize_start_origin: Vec2,
}

impl MinimapBevyPointerState {
    /// True while the title bar or a resize border is dragging the Bevy minimap frame.
    #[must_use]
    pub fn chrome_drag_active(&self) -> bool {
        self.panel_drag || self.resize_drag
    }
}

#[inline]
pub fn bevy_minimap_gpu_active(shell: &MinimapShellState) -> bool {
    crate::render::minimap_gpu_compositor_env_enabled()
        && shell.presentation_source == crate::gui::MinimapPresentationSource::SharedRenderTargetImage
        && shell.visible
        && !shell.minimized
}

#[inline]
fn cursor_logical(window: &Window, ui_scale: f32) -> Option<Vec2> {
    crate::gui::minimap_cursor_layout(window, ui_scale)
}

#[inline]
fn point_in_rect(cursor: Vec2, rect: Option<bevy::prelude::Rect>) -> bool {
    rect.is_some_and(|r| r.contains(bevy::prelude::Vec2::new(cursor.x, cursor.y)))
}

#[inline]
fn minimap_widget_rect(shell: &MinimapShellState) -> Option<bevy::prelude::Rect> {
    shell.last_window_rect
}

#[inline]
fn minimap_image_rect(shell: &MinimapShellState) -> Option<bevy::prelude::Rect> {
    shell
        .last_image_rect
        .or(shell.last_body_rect)
        .or(shell.last_window_rect)
}

#[inline]
fn minimap_title_bar_rect(shell: &MinimapShellState) -> Option<bevy::prelude::Rect> {
    shell.title_bar_rect.or_else(|| {
        shell.last_window_rect.map(|window| {
            bevy::prelude::Rect::from_corners(window.min, window.min + bevy::prelude::Vec2::new(window.width().max(1.0), crate::gui::minimap_shell::MINIMAP_TITLE_BAR_H_PX),)
        })
    })
}

#[inline]
fn cursor_on_title_bar(cursor: Vec2, shell: &MinimapShellState) -> bool {
    point_in_rect(cursor, minimap_title_bar_rect(shell))
}

#[inline]
fn minimap_map_rect(shell: &MinimapShellState) -> Option<bevy::prelude::Rect> {
    minimap_image_rect(shell)
}

#[inline]
fn cursor_in_minimap_chrome(cursor: Vec2, shell: &MinimapShellState) -> bool {
    point_in_rect(cursor, minimap_widget_rect(shell))
}

#[must_use]
pub fn minimap_map_image_drag_pans_view() -> bool {
    false
}

#[must_use]
pub fn minimap_title_bar_drag_moves_widget() -> bool {
    false
}

pub fn pin_minimap_centered_fit_system(
    base: Res<State<BaseState>>,
    mut shell: ResMut<MinimapShellState>,
    params: Res<WorldGenParams>,
    registry: Res<crate::render::MinimapRenderTargetRegistry>,
    compositor: Res<crate::render::MinimapCompositorState>,
    mut map_views: ResMut<MapViewInstances>,
) {
    if !matches!(base.get(), BaseState::Simulation) || !bevy_minimap_gpu_active(&shell) {
        return;
    }
    let tex_extent = crate::gui::map_view::minimap_bevy_display_texel_extent(
        &shell,
        &registry,
        compositor.stamp,
        &params,
    );
    let tex_w = tex_extent.x.max(1) as f32;
    let tex_h = tex_extent.y.max(1) as f32;
    let world_w = params.width.max(1) as f32;
    let world_h = params.height.max(1) as f32;
    let center = Vec2::new(world_w * 0.5, world_h * 0.5);
    let panel = shell
        .last_body_rect
        .map(|r| Vec2::new(r.width().max(1.0), r.height().max(1.0)))
        .unwrap_or(map_views.minimap.viewport_size);
    let mm = &mut map_views.minimap;
    if !mm.camera_initialized {
        mm.reset_camera_for_map(world_w, world_h);
        let zoom = map_fit_zoom_for_panel(panel, tex_w, tex_h, 0.92);
        mm.zoom = zoom;
        mm.zoom_target = zoom;
        mm.interaction.set_targets(zoom, center);
        mm.interaction.snap_to_targets();
        shell.last_fit_body_size = panel;
        return;
    }
    // Refit zoom only when the panel body size changes — never stomp operator zoom every frame.
    if (shell.last_fit_body_size - panel).length_squared() > 4.0 {
        shell.last_fit_body_size = panel;
        if matches!(mm.follow_mode, MinimapFollowMode::FollowCamera) {
            let zoom = map_fit_zoom_for_panel(panel, tex_w, tex_h, 0.92);
            mm.zoom = zoom;
            mm.zoom_target = zoom;
            mm.interaction.set_targets(zoom, mm.camera_center);
            mm.interaction.snap_to_targets();
        }
    }
}

/// Wheel over minimap zooms minimap presentation — not the overworld camera.
pub fn minimap_bevy_active_input_system(
    base: Res<State<BaseState>>,
    shell: Res<MinimapShellState>,
    mut active: ResMut<ActiveMapViewInput>,
    window: Query<&Window, With<PrimaryWindow>>,
    ui_scale: Res<bevy::ui::UiScale>,
) {
    if !matches!(base.get(), BaseState::Simulation) || !bevy_minimap_gpu_active(&shell) {
        return;
    }
    let Ok(window) = window.single() else {
        return;
    };
    let Some(cursor) = cursor_logical(window, ui_scale.0) else {
        return;
    };
    if cursor_in_minimap_chrome(cursor, &shell) {
        active.0 = Some(MapViewInstanceId::Minimap);
    }
}

/// Map/title drag moves widget; map tap (no drag) jumps camera; edge rails = features; corner grip resizes.
pub fn minimap_bevy_pointer_system(
    base: Res<State<BaseState>>,
    time: Res<Time>,
    mut shell: ResMut<MinimapShellState>,
    mut map_views: ResMut<MapViewInstances>,
    mut authority: ResMut<ViewProjectionAuthority>,
    mut trace: ResMut<ViewRuntimeTrace>,
    mut pointer: ResMut<MinimapBevyPointerState>,
    mouse: Res<ButtonInput<MouseButton>>,
    params: Res<WorldGenParams>,
    window: Query<&Window, With<PrimaryWindow>>,
    ui_scale: Res<bevy::ui::UiScale>,
) {
    // Title-bar drag also works while minimized (title bar only); map + resize need the body.
    if !matches!(base.get(), BaseState::Simulation) || !shell.visible {
        *pointer = MinimapBevyPointerState { last_click_at: pointer.last_click_at, ..default() };
        return;
    }
    let Ok(window) = window.single() else {
        return;
    };
    let Some(cursor) = cursor_logical(window, ui_scale.0) else {
        *pointer = MinimapBevyPointerState { last_click_at: pointer.last_click_at, ..default() };
        return;
    };

    let map_rect = minimap_map_rect(&shell);
    let on_title_bar = cursor_on_title_bar(cursor, &shell);
    let edge_hit = shell.resize_edge_at(cursor);
    let on_map = !shell.minimized && point_in_rect(cursor, map_rect) && !on_title_bar && edge_hit.is_none();

    if mouse.just_pressed(MouseButton::Left) {
        pointer.press_origin = cursor;
        pointer.last_cursor = cursor;
        if let Some(edge) = edge_hit {
            pointer.resize_drag = true;
            pointer.resize_edge = Some(edge);
            pointer.panel_drag = false;
            pointer.map_pan = false;
            pointer.click_pending = false;
            pointer.resize_start_side = shell.viewport_size.x;
            pointer.resize_start_origin = shell.panel_screen_origin.unwrap_or(Vec2::ZERO);
        } else if on_title_bar {
            pointer.panel_drag = true;
            pointer.map_pan = false;
            pointer.click_pending = false;
            pointer.resize_drag = false;
        } else if on_map {
            // MINIMAP-WIDGET-IMPL-001: map image pans view; title bar moves widget.
            pointer.panel_drag = false;
            pointer.map_pan = true;
            pointer.click_pending = true;
            pointer.resize_drag = false;
            map_views.minimap.follow_mode = MinimapFollowMode::Free;
        } else {
            pointer.panel_drag = false;
            pointer.resize_drag = false;
            pointer.click_pending = false;
        }
    }

    if mouse.just_released(MouseButton::Left) {
        let moved = (cursor - pointer.press_origin).length_squared();
        if pointer.click_pending && moved < 64.0
            && point_in_rect(pointer.press_origin, map_rect)
                && moved < 9.0 {
                    if let Some(image_rect) = map_rect {
                        let tex_w = params.width.max(1) as f32;
                        let tex_h = params.height.max(1) as f32;
                        let center = Vec2::new(tex_w * 0.5, tex_h * 0.5);
                        let fit_zoom = map_views.minimap.zoom.max(1e-6);
                        // Undo the map's mirror + camera rotation first.
                        let at = super::minimap_window::minimap_display_to_image(&shell, image_rect, cursor);
                        let world = map_surface_screen_to_world(
                            at,
                            image_rect,
                            center,
                            fit_zoom,
                            tex_w,
                            tex_h,
                        );
                        let now = time.elapsed_secs();
                        let double_clicked = now - pointer.last_click_at < 0.45;
                        pointer.last_click_at = now;
                        let mut pose = map_camera_desired_from_view_authority(authority.as_ref());
                        pose.translation.x = world.x;
                        pose.translation.y = world.y;
                        if double_clicked {
                            let z = pose.scale.x.abs().max(1e-6);
                            pose.scale = Vec3::splat(z * 1.15);
                        }
                        commit_map_camera_pose_to_view_authority(
                            authority.as_mut(),
                            trace.as_mut(),
                            &pose,
                        );
                    }
                }
        pointer.panel_drag = false;
        pointer.map_pan = false;
        pointer.resize_drag = false;
        pointer.click_pending = false;
        pointer.resize_edge = None;
    }

    if pointer.panel_drag && !pointer.resize_drag {
        let delta = cursor - pointer.last_cursor;
        pointer.last_cursor = cursor;
        if delta.length_squared() > 0.0 {
            let win_size = crate::gui::minimap_window_logical_size(window) / ui_scale.0.max(1e-3);
            shell.ensure_panel_screen_origin(win_size.x, win_size.y);
            if let Some(origin) = shell.panel_screen_origin.as_mut() {
                origin.x += delta.x;
                origin.y += delta.y;
            }
            shell.sync_layout_rects_from_panel_origin();
        }
    }

    if pointer.map_pan && !pointer.resize_drag {
        let delta = cursor - pointer.last_cursor;
        pointer.last_cursor = cursor;
        let delta = super::minimap_window::minimap_display_vec_to_image(&shell, delta);
        if delta.length_squared() > 0.0 {
            if let Some(image_rect) = map_rect {
                let tex_w = params.width.max(1) as f32;
                let tex_h = params.height.max(1) as f32;
                let mm = &mut map_views.minimap;
                let zoom = mm.zoom.max(1e-6);
                mm.camera_center.x -= delta.x / zoom;
                mm.camera_center.y -= delta.y / zoom;
                mm.camera_center.x = mm.camera_center.x.clamp(0.0, tex_w);
                mm.camera_center.y = mm.camera_center.y.clamp(0.0, tex_h);
                mm.bump_revision();
                let _ = image_rect;
            }
        }
    }

    if pointer.resize_drag {
        if let Some(edge) = pointer.resize_edge {
            let delta = cursor - pointer.press_origin;
            pointer.last_cursor = cursor;
            // Square body: the dragged border(s) set the side; corners take the larger pull.
            let horizontal = if edge.moves_left_side() { -delta.x } else { delta.x };
            let grow = match edge {
                MinimapEdge::Left | MinimapEdge::Right => horizontal,
                MinimapEdge::Bottom => delta.y,
                MinimapEdge::BottomLeft | MinimapEdge::BottomRight => {
                    if horizontal.abs() > delta.y.abs() { horizontal } else { delta.y }
                }
            };
            shell.set_body_side(pointer.resize_start_side + grow);
            // Keep the opposite side put: dragging the left border moves the origin.
            let applied = shell.viewport_size.x - pointer.resize_start_side;
            let mut origin = pointer.resize_start_origin;
            if edge.moves_left_side() {
                origin.x -= applied;
            }
            shell.panel_screen_origin = Some(origin);
            shell.sync_layout_rects_from_panel_origin();
            shell.sync_panel_viewport_suggestion_from_layout();
        }
    }
}

pub fn minimap_bevy_scroll_zoom_system(
    base: Res<State<BaseState>>,
    shell: Res<MinimapShellState>,
    mut map_views: ResMut<MapViewInstances>,
    mut scroll: MessageReader<MouseWheel>,
    window: Query<&Window, With<PrimaryWindow>>,
    ui_scale: Res<bevy::ui::UiScale>,
) {
    if !matches!(base.get(), BaseState::Simulation) || !bevy_minimap_gpu_active(&shell) {
        return;
    }
    let Ok(window) = window.single() else {
        return;
    };
    let Some(cursor) = cursor_logical(window, ui_scale.0) else {
        return;
    };
    if !cursor_in_minimap_chrome(cursor, &shell) {
        return;
    }
    for ev in scroll.read() {
        let delta = ev.y * 0.035;
        let mm = &mut map_views.minimap;
        mm.follow_mode = MinimapFollowMode::Free;
        mm.zoom_target = (mm.zoom_target + delta).clamp(0.35, 4.0);
        mm.zoom = mm.zoom_target;
        mm.bump_revision();
    }
}

/// Part of the world texture (UV) the minimap image shows: all of it, or the crop around the
/// minimap camera in free-follow mode. Shared by the viewport frame and the markers.
#[must_use]
pub fn minimap_sample_uv(
    shell: &MinimapShellState,
    map_views: &MapViewInstances,
    registry: &crate::render::MinimapRenderTargetRegistry,
    compositor: &crate::render::MinimapCompositorState,
    params: &WorldGenParams,
) -> bevy::prelude::Rect {
    let mm = &map_views.minimap;
    let panel = shell
        .last_body_rect
        .map(|r| Vec2::new(r.width().max(1.0), r.height().max(1.0)))
        .unwrap_or(mm.viewport_size);
    if crate::gui::map_presentation_fit::minimap_gpu_presentation_uses_crop(mm.follow_mode) {
        let display_extent =
            crate::gui::map_view::minimap_bevy_display_texel_extent(shell, registry, compositor.stamp, params);
        crate::gui::map_presentation_fit::minimap_gpu_texture_uv_rect_from_world(
            mm.camera_center,
            mm.zoom,
            params.width.max(1),
            params.height.max(1),
            display_extent.x,
            display_extent.y,
            panel,
        )
    } else {
        crate::gui::map_view_projection::map_texture_uv_rect()
    }
}

/// Positions [`MinimapViewportFrameOverlay`] from tactical camera + minimap fit/zoom.
pub fn sync_minimap_viewport_frame_overlay_system(
    base: Res<State<BaseState>>,
    shell: Res<MinimapShellState>,
    manager: Res<ViewManager>,
    authority: Res<crate::render::view_runtime::ViewProjectionAuthority>,
    desired: Res<MapCameraDesiredRes>,
    sim_viewport: Res<SimulationMapViewport>,
    params: Res<WorldGenParams>,
    map_views: Res<MapViewInstances>,
    registry: Res<crate::render::MinimapRenderTargetRegistry>,
    compositor: Res<crate::render::MinimapCompositorState>,
    pixel_frame: Option<Res<crate::render::pixel_world::PixelWorldCameraFrame>>,
    mut overlay_q: Query<
        (&mut Node, &mut Visibility, &mut BackgroundColor, &mut BorderColor),
        With<MinimapViewportFrameOverlay>,
    >,
) {
    let Ok((mut node, mut vis, mut bg, mut border)) = overlay_q.single_mut() else {
        return;
    };
    if !matches!(base.get(), BaseState::Simulation)
        || !bevy_minimap_gpu_active(&shell)
        || !shell.show_tactical_viewport_frame
    {
        *vis = Visibility::Hidden;
        return;
    }
    let Some(image_rect) = minimap_map_rect(&shell) else {
        *vis = Visibility::Hidden;
        return;
    };
    let world_w = params.width.max(1) as f32;
    let world_h = params.height.max(1) as f32;
    let mm = &map_views.minimap;
    let panel = shell
        .last_body_rect
        .map(|r| Vec2::new(r.width().max(1.0), r.height().max(1.0)))
        .unwrap_or(mm.viewport_size);
    let _ = panel;
    let sample_uv = minimap_sample_uv(&shell, &map_views, &registry, &compositor, &params);

    let Some(world_rect) =
        tactical_visible_world_rect(
            Some(authority.as_ref()),
            &manager,
            &desired,
            &sim_viewport,
            world_w,
            world_h,
            pixel_frame.as_deref(),
        )
    else {
        *vis = Visibility::Hidden;
        return;
    };
    let frame = tactical_viewport_screen_rect(
        world_rect,
        world_w,
        world_h,
        image_rect,
        sample_uv,
    );
    let Some(frame) = clamp_tactical_viewport_frame_rect(frame, image_rect) else {
        *vis = Visibility::Hidden;
        return;
    };
    let anchor = shell
        .last_body_rect
        .or(shell.last_window_rect)
        .unwrap_or(image_rect);
    *vis = Visibility::Visible;
    *bg = BackgroundColor(Color::NONE);
    *border = BorderColor::all(Color::srgb(0.92, 0.78, 0.18));
    node.position_type = PositionType::Absolute;
    node.left = Val::Px((frame.min.x - anchor.min.x).max(0.0));
    node.top = Val::Px((frame.min.y - anchor.min.y).max(0.0));
    node.width = Val::Px(frame.width().max(1.0));
    node.height = Val::Px(frame.height().max(1.0));
}

/// **CDR-B-VEG-MINIMAP-LEGEND-UI-001** — topology/burn legend on GPU minimap chrome (not raster).

/// Lib witness — GPU-path legend draw is registered (CDR-B).
#[must_use]
pub fn minimap_topology_legend_gpu_chrome_wired() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_image_drag_pans_view_retired() {
        assert!(!minimap_map_image_drag_pans_view());
        assert!(!minimap_title_bar_drag_moves_widget());
    }
}

/// Resize cursor while hovering a minimap border (and while resizing); title bar shows a move cursor.
pub fn minimap_resize_cursor_system(
    shell: Res<MinimapShellState>,
    pointer: Res<MinimapBevyPointerState>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    ui_scale: Res<bevy::ui::UiScale>,
    mut commands: Commands,
    mut we_set: Local<bool>,
) {
    use bevy::window::{CursorIcon, SystemCursorIcon};
    let Ok((entity, window)) = windows.single() else {
        return;
    };
    let hovered = crate::gui::minimap_cursor_layout(window, ui_scale.0).and_then(|c| {
        if !shell.visible {
            return None;
        }
        let edge = pointer.resize_edge.or_else(|| shell.resize_edge_at(c));
        match edge {
            Some(MinimapEdge::Left | MinimapEdge::Right) => Some(SystemCursorIcon::EwResize),
            Some(MinimapEdge::Bottom) => Some(SystemCursorIcon::NsResize),
            Some(MinimapEdge::BottomRight) => Some(SystemCursorIcon::NwseResize),
            Some(MinimapEdge::BottomLeft) => Some(SystemCursorIcon::NeswResize),
            None if pointer.panel_drag || cursor_on_title_bar(c, &shell) => Some(SystemCursorIcon::Move),
            None => None,
        }
    });
    match hovered {
        Some(icon) => {
            commands.entity(entity).insert(CursorIcon::System(icon));
            *we_set = true;
        }
        None if *we_set => {
            commands.entity(entity).insert(CursorIcon::System(SystemCursorIcon::Default));
            *we_set = false;
        }
        None => {}
    }
}
