//! RND-02 GPU-C.2 — vegetation flat-layer quads → [`GPUBufferRegistry`] storage.
//!
//! The main world publishes one [`VegGpuQuadFrame`] (frustum-filtered, packed quads); extraction
//! copies it to the render world (an `Arc` clone, no row copy); [`prepare_veg_quad_instance_storage`]
//! writes the rows into [`VEG_QUAD_INSTANCES_BUFFER`] only when the frame revision changes.
//! Drawn by [`crate::render::pipelines::gpu_veg_quad_draw`] with
//! `assets/shaders/veg/veg_instance_draw.wgsl` (storage @group(1) @binding(0)).

use std::sync::Arc;

use bevy::prelude::*;
use bevy::render::{
    extract_resource::{ExtractResource, ExtractResourcePlugin},
    render_resource::BufferUsages,
    renderer::{RenderDevice, RenderQueue},
    Render, RenderApp, RenderSystems,
};
use bytemuck::{Pod, Zeroable};

use crate::render::core::gpu_buffer_registry::{
    BufferVisibility, GPUBufferRegistry, RegisteredBufferDescriptor, VEG_QUAD_INSTANCES_BUFFER,
};

/// One axis-aligned vegetation quad. Two `vec4` lanes (MEM-02): no implicit padding.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuVegQuadInstance {
    /// `xy` = centre in world tiles, `zw` = half extents.
    pub center_half: [f32; 4],
    /// Linear RGBA.
    pub color: [f32; 4],
}

impl GpuVegQuadInstance {
    /// Quad from rect corners `(x0, y0)`–`(x1, y1)`.
    #[must_use]
    pub fn from_rect(x0: f32, y0: f32, x1: f32, y1: f32, color: [f32; 4]) -> Self {
        Self {
            center_half: [(x0 + x1) * 0.5, (y0 + y1) * 0.5, (x1 - x0) * 0.5, (y1 - y0) * 0.5],
            color,
        }
    }
}

/// Packed, frustum-filtered vegetation quads for the GPU draw. Single writer:
/// `world_map_vegetation_mesh::pack_world_map_vegetation_draw`.
#[derive(Resource, Clone, Debug, ExtractResource)]
#[extract_app(RenderApp)]
pub struct VegGpuQuadFrame {
    pub quads: Arc<Vec<GpuVegQuadInstance>>,
    /// Bumps on every publish; the render world re-uploads only when it changes.
    pub revision: u64,
    /// Plants drawn this frame (flat layer, either path).
    pub symbols: u32,
    /// Last frustum cull counters (BOOK-S3 / RND-02).
    pub submitted: u32,
    pub visible: u32,
    pub culled: u32,
}

impl Default for VegGpuQuadFrame {
    fn default() -> Self {
        Self {
            quads: Arc::new(Vec::new()),
            revision: 0,
            symbols: 0,
            submitted: 0,
            visible: 0,
            culled: 0,
        }
    }
}

/// Registers the extract + render-world upload (no-op without a render sub-app, e.g. headless tests).
pub fn register_veg_quad_instance_storage_upload(app: &mut App) {
    app.init_resource::<VegGpuQuadFrame>();
    if app.get_sub_app(RenderApp).is_none() {
        return;
    }
    app.add_plugins(ExtractResourcePlugin::<VegGpuQuadFrame>::default());
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app.add_systems(
        Render,
        prepare_veg_quad_instance_storage.in_set(RenderSystems::PrepareBindGroups),
    );
}

#[derive(Default)]
pub(crate) struct VegUploadState {
    frame: u64,
    uploaded_revision: Option<u64>,
}

/// Rows reserved for `n` quads: 25% headroom, floor 1024, so growth reallocates (and rebuilds the
/// bind group) rarely.
#[must_use]
pub(crate) fn veg_reserve_rows(n: usize) -> usize {
    (n + n / 4).max(1024)
}

pub(crate) fn prepare_veg_quad_instance_storage(
    mut state: Local<VegUploadState>,
    frame: Option<Res<VegGpuQuadFrame>>,
    mut registry: ResMut<GPUBufferRegistry>,
    render_device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let Some(frame) = frame else {
        return;
    };
    if state.uploaded_revision == Some(frame.revision) && registry.get(VEG_QUAD_INSTANCES_BUFFER).is_some() {
        return;
    }
    state.frame = state.frame.wrapping_add(1);
    let stride = std::mem::size_of::<GpuVegQuadInstance>() as u32;
    let uploaded = registry.upload_pod_slice(
        &render_device,
        &queue,
        RegisteredBufferDescriptor {
            id: VEG_QUAD_INSTANCES_BUFFER,
            size_bytes: 0,
            usage: BufferUsages::COPY_DST | BufferUsages::STORAGE,
            visibility: BufferVisibility::RenderAndCompute,
            stride,
        },
        veg_reserve_rows(frame.quads.len()),
        frame.quads.as_slice(),
        state.frame,
    );
    if uploaded.is_ok() {
        state.uploaded_revision = Some(frame.revision);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn veg_quad_pod_layout_is_two_vec4_lanes() {
        assert_eq!(std::mem::size_of::<GpuVegQuadInstance>(), 32);
        assert_eq!(std::mem::align_of::<GpuVegQuadInstance>(), 4);
    }

    #[test]
    fn from_rect_packs_centre_and_half_extents() {
        let q = GpuVegQuadInstance::from_rect(1.0, 2.0, 5.0, 4.0, [0.1, 0.2, 0.3, 0.4]);
        assert_eq!(q.center_half, [3.0, 3.0, 2.0, 1.0]);
        assert_eq!(q.color, [0.1, 0.2, 0.3, 0.4]);
        let bytes: &[u8] = bytemuck::bytes_of(&q);
        assert_eq!(bytes.len(), 32);
    }

    #[test]
    fn reserve_rows_has_floor_and_headroom() {
        assert_eq!(veg_reserve_rows(0), 1024);
        assert_eq!(veg_reserve_rows(4000), 5000);
    }

    #[test]
    fn default_frame_is_empty_and_clone_shares_rows() {
        let f = VegGpuQuadFrame::default();
        assert!(f.quads.is_empty());
        let g = VegGpuQuadFrame {
            quads: Arc::new(vec![GpuVegQuadInstance::default(); 3]),
            ..Default::default()
        };
        let h = g.clone();
        assert!(Arc::ptr_eq(&g.quads, &h.quads), "extract clone must not copy rows");
    }
}
