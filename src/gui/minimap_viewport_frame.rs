//! Tactical map viewport indicator on the simulation minimap (MINIMAP-UX-002).
//!
//! Draws a frame on the minimap raster showing where the main play camera is looking.
//! When PixelWorld 3D is active, that is the ground footprint of
//! [`PixelWorldCameraFrame`]; otherwise the 2D tactical ortho box.

use bevy::math::{Rect, Vec2};

use crate::gui::tactical::map_camera::sim_map_visible_world_span;
use crate::gui::view_authority::tactical_camera_world_pose;
use crate::gui::{MapCameraDesired, SimulationMapViewport, ViewId, ViewManager};
use crate::render::pixel_world::PixelWorldCameraFrame;
use crate::render::view_runtime::ViewProjectionAuthority;

/// Map world-tile coordinates into minimap image space (after strict fit + UV crop).
#[must_use]
pub fn world_tile_to_minimap_screen(
    world_xy: Vec2,
    tex_w: f32,
    tex_h: f32,
    image_rect: bevy::prelude::Rect,
    sample_uv: bevy::prelude::Rect,
) -> bevy::prelude::Vec2 {
    let u = (world_xy.x / tex_w.max(1.0)).clamp(0.0, 1.0);
    let v = (world_xy.y / tex_h.max(1.0)).clamp(0.0, 1.0);
    let uv = bevy::prelude::Vec2::new(u, v);
    let uv_w = sample_uv.width().max(1e-6);
    let uv_h = sample_uv.height().max(1e-6);
    let rel_u = (uv.x - sample_uv.min.x) / uv_w;
    let rel_v = (uv.y - sample_uv.min.y) / uv_h;
    bevy::prelude::Vec2::new(
        image_rect.min.x + rel_u * image_rect.width(),
        image_rect.min.y + rel_v * image_rect.height(),
    )
}

/// Visible world-tile AABB for the play camera on the minimap.
///
/// Prefers [`PixelWorldCameraFrame`] ground_min/ground_max when the voxel camera is
/// active so the frame matches the 3D ground footprint instead of the 2D tactical box.
/// Falls back to the tactical ortho span / ViewManager rect.
#[must_use]
pub fn tactical_visible_world_rect(
    authority: Option<&ViewProjectionAuthority>,
    manager: &ViewManager,
    desired: &MapCameraDesired,
    sim_viewport: &SimulationMapViewport,
    tex_w: f32,
    tex_h: f32,
    pixel_frame: Option<&PixelWorldCameraFrame>,
) -> Option<Rect> {
    if let Some(frame) = pixel_frame.filter(|f| f.active) {
        let span = frame.ground_max - frame.ground_min;
        if span.x > 1e-3 && span.y > 1e-3 {
            return Some(clamp_world_rect_to_map(
                Rect::from_corners(frame.ground_min, frame.ground_max),
                tex_w,
                tex_h,
            ));
        }
    }

    let (cam, zoom) = tactical_camera_world_pose(authority, manager, desired);

    if sim_viewport.is_adequate_for_camera() {
        let zoom = zoom.max(1e-4);
        let (fw, fh) = sim_map_visible_world_span(sim_viewport, zoom, tex_w, tex_h);
        if fw > 1e-3 && fh > 1e-3 {
            return Some(clamp_world_rect_to_map(
                Rect::from_center_half_size(cam, Vec2::new(fw * 0.5, fh * 0.5)),
                tex_w,
                tex_h,
            ));
        }
    }

    // Early boot: ViewManager rect before sim viewport measure is ready.
    if let Some(view) = manager.view(ViewId::WorldMain) {
        let r = view.visible_world_rect();
        if r.width() > 1e-3 && r.height() > 1e-3 {
            return Some(clamp_world_rect_to_map(r, tex_w, tex_h));
        }
    }
    None
}

#[inline]
fn clamp_world_rect_to_map(rect: Rect, tex_w: f32, tex_h: f32) -> Rect {
    let max = Vec2::new(tex_w.max(1.0), tex_h.max(1.0));
    Rect::from_corners(
        Vec2::new(rect.min.x.clamp(0.0, max.x), rect.min.y.clamp(0.0, max.y)),
        Vec2::new(rect.max.x.clamp(0.0, max.x), rect.max.y.clamp(0.0, max.y)),
    )
}

/// Screen-space rectangle for the tactical viewport on the minimap image.
#[must_use]
pub fn tactical_viewport_screen_rect(
    world_rect: Rect,
    tex_w: f32,
    tex_h: f32,
    image_rect: bevy::prelude::Rect,
    sample_uv: bevy::prelude::Rect,
) -> bevy::prelude::Rect {
    let corners = [
        Vec2::new(world_rect.min.x, world_rect.min.y),
        Vec2::new(world_rect.max.x, world_rect.min.y),
        Vec2::new(world_rect.max.x, world_rect.max.y),
        Vec2::new(world_rect.min.x, world_rect.max.y),
    ];
    let mut min = bevy::prelude::Vec2::new(f32::INFINITY, f32::INFINITY);
    let mut max = bevy::prelude::Vec2::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
    for c in corners {
        let p = world_tile_to_minimap_screen(c, tex_w, tex_h, image_rect, sample_uv);
        min = min.min(p);
        max = max.max(p);
    }
    bevy::prelude::Rect::from_corners(min, max)
}

/// Gold wire frame + light fill: "you are here / this is your zoom window" on the minimap.
pub fn paint_tactical_viewport_frame_on_minimap() {}

/// Clamp tactical viewport frame to minimap image bounds (MINIMAP-REWIRE-001).
#[must_use]
pub fn clamp_tactical_viewport_frame_rect(
    frame: bevy::prelude::Rect,
    image_rect: bevy::prelude::Rect,
) -> Option<bevy::prelude::Rect> {
    let clamped = frame.intersect(image_rect);
    if clamped.width() >= 2.0 && clamped.height() >= 2.0 {
        Some(clamped)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_tile_corners_map_inside_image_rect() {
        let image = bevy::prelude::Rect::from_corners(
            bevy::prelude::Vec2::new(10.0, 20.0),
            bevy::prelude::Vec2::new(10.0, 20.0) + bevy::prelude::Vec2::new(200.0, 100.0),
        );
        let uv = bevy::prelude::Rect::from_corners(
            bevy::prelude::Vec2::new(0.0, 0.0),
            bevy::prelude::Vec2::new(1.0, 1.0),
        );
        let p0 = world_tile_to_minimap_screen(Vec2::ZERO, 320.0, 320.0, image, uv);
        let p1 = world_tile_to_minimap_screen(Vec2::new(320.0, 320.0), 320.0, 320.0, image, uv);
        assert!((p0.x - 10.0).abs() < 0.5);
        assert!((p0.y - 20.0).abs() < 0.5);
        assert!((p1.x - 210.0).abs() < 0.5);
        assert!((p1.y - 120.0).abs() < 0.5);
    }

    #[test]
    fn pixel_world_ground_footprint_wins_when_active() {
        let frame = PixelWorldCameraFrame {
            active: true,
            ground_min: Vec2::new(10.0, 20.0),
            ground_max: Vec2::new(40.0, 50.0),
            ..Default::default()
        };
        let manager = ViewManager::default();
        let desired = MapCameraDesired::default();
        let sim_viewport = SimulationMapViewport::default();
        let rect = tactical_visible_world_rect(
            None,
            &manager,
            &desired,
            &sim_viewport,
            320.0,
            320.0,
            Some(&frame),
        )
        .expect("pixel ground footprint");
        assert!((rect.min.x - 10.0).abs() < 1e-3);
        assert!((rect.min.y - 20.0).abs() < 1e-3);
        assert!((rect.max.x - 40.0).abs() < 1e-3);
        assert!((rect.max.y - 50.0).abs() < 1e-3);
    }
}
