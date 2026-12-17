//! Shared PixelWorld ground-footprint cull (PLAN-3D-UNITS **U-2**, reuse for **DX-3** trees).
//!
//! Presentation-only. One AABB / point test against [`PixelWorldCameraFrame`] so vehicle
//! instances and (later) GPU tree instances do not each invent a cull path.

use bevy::prelude::Vec2;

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
