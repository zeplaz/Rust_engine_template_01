//! GPU instance rows for repeated site windows and untextured equipment boxes.
//!
//! Presentation only. The CPU site mesh stays complete until [`PixelWorldSiteGpuReady`].
//! After that, [`sync_pixel_world_sites`] publishes these rows and leaves the repeated
//! quads out of the baked mesh.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use bevy::prelude::*;
use bevy::render::extract_resource::ExtractResource;
use bytemuck::{Pod, Zeroable};

/// One repeated window quad or equipment box.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuSiteInstance {
    /// World origin xyz, kind (0 quad, 1 box).
    pub origin_kind: [f32; 4],
    /// Quad edge U or box size xyz. Publication writes the light table index to w.
    pub extent: [f32; 4],
    /// Quad edge V, or box side colour rgb.
    pub edge_or_side: [f32; 4],
    /// Quad colour, or box top colour.
    pub color: [f32; 4],
}

impl GpuSiteInstance {
    pub fn quad(corners: [Vec3; 4], color: [f32; 4]) -> Self {
        let u = corners[1] - corners[0];
        let v = corners[3] - corners[0];
        Self {
            origin_kind: [corners[0].x, corners[0].y, corners[0].z, 0.0],
            extent: [u.x, u.y, u.z, 0.0],
            edge_or_side: [v.x, v.y, v.z, 0.0],
            color,
        }
    }

    pub fn open_box(lo: Vec3, hi: Vec3, top: [f32; 4], side: [f32; 4]) -> Self {
        let size = hi - lo;
        Self {
            origin_kind: [lo.x, lo.y, lo.z, 1.0],
            extent: [size.x, size.y, size.z, 0.0],
            edge_or_side: [side[0], side[1], side[2], side[3]],
            color: top,
        }
    }
}

/// Main-world publish of unlit geometry and independently versioned lighting.
/// Single writer: submit_site_visibility, after mesh sync.
#[derive(Resource, Clone, Debug, ExtractResource)]
#[extract_app(bevy::render::RenderApp)]
pub struct PixelWorldSiteGpuFrame {
    pub rows: Arc<Vec<GpuSiteInstance>>,
    pub revision: u64,
    /// One [powered, glow eligible, reserved, reserved] per section in draw-book order.
    pub lights: Arc<Vec<[f32; 4]>>,
    pub light_revision: u64,
    /// [unpowered dim, powered window glow, reserved, reserved] per frame.
    pub daylight: [f32; 4],
    pub active: bool,
}

impl Default for PixelWorldSiteGpuFrame {
    fn default() -> Self {
        Self {
            rows: Arc::new(Vec::new()),
            revision: 0,
            lights: Arc::new(Vec::new()),
            light_revision: 0,
            daylight: [1.0, 0.0, 0.0, 0.0],
            active: false,
        }
    }
}

impl PixelWorldSiteGpuFrame {
    pub(super) fn publish_rows(&mut self, rows: Vec<GpuSiteInstance>) -> bool {
        if self.rows.as_slice() == rows.as_slice() {
            return false;
        }
        self.active = !rows.is_empty();
        self.rows = Arc::new(rows);
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub(super) fn publish_lights(&mut self, lights: Vec<[f32; 4]>) {
        if self.lights.as_slice() != lights.as_slice() {
            self.lights = Arc::new(lights);
            self.light_revision = self.light_revision.wrapping_add(1);
        }
    }
}

/// Render world sets this when the site instance pipeline is ready.
#[derive(Resource, Clone, Default)]
pub struct PixelWorldSiteGpuReady(pub Arc<AtomicBool>);

impl PixelWorldSiteGpuReady {
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    pub fn set(&self, ready: bool) {
        self.0.store(ready, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_instance_is_four_vec4_lanes() {
        assert_eq!(std::mem::size_of::<GpuSiteInstance>(), 64);
    }

    #[test]
    fn a_quad_keeps_its_first_three_corners() {
        let corners = [
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(2.0, 2.0, 3.0),
            Vec3::new(2.0, 4.0, 3.0),
            Vec3::new(1.0, 4.0, 3.0),
        ];
        let row = GpuSiteInstance::quad(corners, [1.0, 0.5, 0.25, 1.0]);
        let origin = Vec3::from_slice(&row.origin_kind[..3]);
        let u = Vec3::from_slice(&row.extent[..3]);
        let v = Vec3::from_slice(&row.edge_or_side[..3]);
        assert_eq!(origin, corners[0]);
        assert_eq!(origin + u, corners[1]);
        assert_eq!(origin + v, corners[3]);
        assert_eq!(origin + u + v, corners[2]);
    }
}
