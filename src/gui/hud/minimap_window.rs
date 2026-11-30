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

/// Title bar of the GPU minimap window (drag-grab strip; mirrors the egui `Minimap` window header).
/// MINIMAP-WIDGET-IMPL-001 chrome — positioned by [`sync_minimap_chrome_layout_system`].
#[derive(Component)]
pub struct MinimapChromeTitleBar;

/// Title caption text inside [`MinimapChromeTitleBar`].
#[derive(Component)]
pub struct MinimapChromeTitleText;

/// Overlay-toggle affordance hint shown in the title bar (mirrors egui toolbar's frame/overlay row).
#[derive(Component)]
pub struct MinimapChromeOverlayHint;

/// Bottom-right resize grip; visible target for the resize path in `minimap_bevy_pointer_system`.
#[derive(Component)]
pub struct MinimapChromeResizeGrip;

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
            PostUpdate,
            (
                sync_minimap_chrome_root_system,
                sync_minimap_chrome_layout_system,
                sync_minimap_gpu_image_node_system,
                super::minimap_bevy_interaction::minimap_bevy_pointer_system,
                super::minimap_bevy_interaction::sync_minimap_viewport_frame_overlay_system,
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
    chrome_q: Query<&Node, (With<MinimapChromeRoot>, Without<MinimapGpuImageNode>)>,
    mut gpu_q: Query<
        (&mut Node, &mut Visibility, &mut bevy::ui::widget::ImageNode),
        (With<MinimapGpuImageNode>, Without<MinimapChromeRoot>),
    >,
) {
    let Ok((mut node, mut vis, mut image)) = gpu_q.single_mut() else {
        return;
    };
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
    let _ = chrome_q; // root geometry mirrors `last_window_rect`; rects come from the shell directly.
    if let (Some(content), Some(body)) = (shell.last_window_rect, shell.last_body_rect) {
        let root_origin = bevy::prelude::Vec2::new(content.min.x - pad, content.min.y - pad);
        node.position_type = PositionType::Absolute;
        node.left = Val::Px(body.min.x - root_origin.x);
        node.top = Val::Px(body.min.y - root_origin.y);
        node.width = Val::Px(body.width().max(1.0));
        node.height = Val::Px(body.height().max(1.0));
        // Image fills exactly the body rect — this IS the painted-image rect.
        shell.last_image_rect = Some(body);
    } else {
        node.width = Val::Percent(100.0);
        node.height = Val::Percent(100.0);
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
    if !minimap.visible || minimap.minimized {
        *vis = Visibility::Hidden;
        return;
    }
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
    // CONTENT rect = origin + authoritative content size. `sync_layout_rects_from_panel_origin`
    // writes `last_window_rect`/`last_image_rect`/title/rails/grip as the CONTENT box (not the outer
    // stroke box), so the next-frame read is stable.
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

/// MINIMAP-WIDGET-IMPL-001 — position the title bar + resize grip chrome children inside the chrome
/// root, mirroring the `MinimapShellState` hit-test rects so the *visible* targets line up with the
/// pointer system's `title_bar_rect` / `resize_grip_rect`. Read-only over the size authority: it only
/// places children inside the already-resolved content box, never resizes the panel.
#[allow(clippy::type_complexity)]
fn sync_minimap_chrome_layout_system(
    minimap: Res<MinimapShellState>,
    mut title_q: Query<
        &mut Node,
        (
            With<MinimapChromeTitleBar>,
            Without<MinimapChromeResizeGrip>,
        ),
    >,
    mut grip_q: Query<
        &mut Node,
        (
            With<MinimapChromeResizeGrip>,
            Without<MinimapChromeTitleBar>,
        ),
    >,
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
    if let (Ok(mut grip), Some(g)) = (grip_q.single_mut(), minimap.resize_grip_rect) {
        grip.position_type = PositionType::Absolute;
        grip.left = Val::Px(g.min.x - root_origin.x);
        grip.top = Val::Px(g.min.y - root_origin.y);
        grip.width = Val::Px(g.width().max(1.0));
        grip.height = Val::Px(g.height().max(1.0));
    }
}
