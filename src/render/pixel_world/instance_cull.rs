//! Shared PixelWorld ground-footprint cull (PLAN-3D-UNITS **U-2**, reuse for **DX-3** trees).
//!
//! Presentation-only. One AABB / point test against [`PixelWorldCameraFrame`] so vehicle
//! instances and (later) GPU tree instances do not each invent a cull path.

use bevy::prelude::{Vec2, Vec3};

use super::camera::PixelWorldCameraFrame;

/// Expanded camera ground footprint used for instance culling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundCullRect {
    pub min: Vec2,
    pub max: Vec2,
}

impl GroundCullRect {
    #[must_use]
    pub fn from_camera(cam: &PixelWorldCameraFrame, margin_tiles: f32) -> Self {
        let m = Vec2::splat(margin_tiles.max(0.0));
        Self {
            min: cam.ground_min - m,
            max: cam.ground_max + m,
        }
    }

    /// What the screen shows, out to whole squares of `step` tiles: the same rectangle until the camera
    /// has moved on by a square, for meshes that are built only when it changes.
    #[must_use]
    pub fn from_camera_stepped(cam: &PixelWorldCameraFrame, margin_tiles: f32, step: f32) -> Self {
        let r = Self::from_camera(cam, margin_tiles);
        Self { min: (r.min / step).floor() * step, max: (r.max / step).ceil() * step }
    }

    /// Every spot between ground heights `lo_h` and `hi_h` that the screen can show. The plain camera
    /// footprint is right only for ground level with the focus: hills and valleys reach past it.
    #[must_use]
    pub fn from_camera_relief(cam: &PixelWorldCameraFrame, lo_h: f32, hi_h: f32, margin_tiles: f32) -> Self {
        let mut r = Self::from_camera(cam, 0.0);
        let reach = cam.eye.distance(Vec3::new(cam.focus.x, cam.focus_height, -cam.focus.y)) * 8.0;
        let (a, b) = (cam.screen_min, cam.screen_max);
        for corner in [a, Vec2::new(b.x, a.y), b, Vec2::new(a.x, b.y)] {
            let Some((o, d)) = cam.ray(corner) else { continue };
            for h in [lo_h, hi_h] {
                let t = if d.y < -1e-3 { ((o.y - h) / -d.y).clamp(0.0, reach) } else { reach };
                let p = o + d * t;
                r.min = r.min.min(Vec2::new(p.x, -p.z));
                r.max = r.max.max(Vec2::new(p.x, -p.z));
            }
        }
        let m = Vec2::splat(margin_tiles.max(0.0));
        Self { min: r.min - m, max: r.max + m }
    }

    #[must_use]
    pub fn contains_point(self, p: Vec2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }

    #[must_use]
    pub fn overlaps_aabb(self, aabb_min: Vec2, aabb_max: Vec2) -> bool {
        aabb_min.x <= self.max.x
            && aabb_max.x >= self.min.x
            && aabb_min.y <= self.max.y
            && aabb_max.y >= self.min.y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_chunks_touching_any_footprint_edge_remain_visible() {
        let r = GroundCullRect {
            min: Vec2::new(-2.0, 4.0),
            max: Vec2::new(10.0, 20.0),
        };
        let size = Vec2::splat(4.0);
        for (origin, outward) in [
            (Vec2::new(-6.0, 8.0), -Vec2::X),
            (Vec2::new(10.0, 8.0), Vec2::X),
            (Vec2::new(1.0, 0.0), -Vec2::Y),
            (Vec2::new(1.0, 20.0), Vec2::Y),
        ] {
            assert!(r.overlaps_aabb(origin, origin + size));
            let outside = origin + outward * 0.01;
            assert!(!r.overlaps_aabb(outside, outside + size));
        }
    }

    #[test]
    fn margin_and_aabb_overlap() {
        let r = GroundCullRect {
            min: Vec2::new(-2.0, -2.0),
            max: Vec2::new(12.0, 12.0),
        };
        assert!(r.contains_point(Vec2::new(-1.0, 5.0)));
        assert!(!r.contains_point(Vec2::new(-3.0, 5.0)));
        assert!(r.overlaps_aabb(Vec2::new(9.0, 9.0), Vec2::new(12.0, 12.0)));
        assert!(!r.overlaps_aabb(Vec2::new(13.0, 13.0), Vec2::new(14.0, 14.0)));
    }
}
