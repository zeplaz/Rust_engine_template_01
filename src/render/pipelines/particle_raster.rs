//! Shared raster steps for expanded-billboard particle passes (fire, water).
//!
//! Each pass keeps its own globals, shader, registration, draw call and `init_*_pipeline` queue site (RND-10).
//! What a pass may vary here is listed in [`ParticleRasterSpec`].

use std::borrow::Cow;

use bevy::core_pipeline::core_2d::CORE_2D_DEPTH_FORMAT;
use bevy::prelude::*;
use bevy::render::{
    render_resource::{
        binding_types::uniform_buffer, encase::internal::WriteInto, BindGroup, BindGroupEntry,
        BindGroupLayoutDescriptor, BindGroupLayoutEntries, BindGroupLayoutEntry, BindingResource, BindingType,
        BlendComponent, BlendFactor, BlendOperation, BlendState, BufferBinding, BufferBindingType, ColorTargetState,
        ColorWrites, CompareFunction, DepthBiasState, DepthStencilState, FragmentState, FrontFace, LoadOp,
        MultisampleState, PipelineCache, PolygonMode, PrimitiveState, PrimitiveTopology, RenderPassDescriptor,
        RenderPipeline, RenderPipelineDescriptor, ShaderStages, ShaderType, StencilFaceState, StencilState, StoreOp,
        TextureFormat, UniformBuffer, VertexState,
    },
    render_phase::TrackedRenderPass,
    renderer::{RenderContext, RenderDevice, RenderQueue},
    view::{ViewDepthStencilTexture, ViewTarget},
};

use crate::render::core::gpu_buffer_registry::GPUBufferEntry;
use crate::render::pipelines::core2d_overlay_order::CORE2D_OVERLAY_SDR_FORMAT;
use crate::render::ExtractedCameraMetrics;

pub const MSAA_SAMPLES: [u32; 4] = [1, 2, 4, 8];

/// Index of a sample count in the prebuilt `[hdr][msaa]` pipeline table.
#[inline]
pub fn msaa_index(samples: u32) -> usize {
    MSAA_SAMPLES.iter().position(|&s| s == samples).unwrap_or(2)
}

/// Everything that differs between particle raster pipelines, apart from the shader and globals type.
pub struct ParticleRasterSpec {
    pub label: &'static str,
    pub globals_layout: &'static str,
    pub expanded_layout: &'static str,
    pub globals_bind_group: &'static str,
    pub expanded_bind_group: &'static str,
    pub depth_bias_constant: i32,
    pub depth_bias_slope: f32,
}

/// Group 0 is the globals uniform, group 1 the expanded vertex storage.
pub struct ParticleRasterLayouts {
    globals: BindGroupLayoutDescriptor,
    expanded: BindGroupLayoutDescriptor,
}

impl ParticleRasterLayouts {
    pub fn new<G: ShaderType>(spec: &ParticleRasterSpec) -> Self {
        Self {
            globals: BindGroupLayoutDescriptor::new(
                spec.globals_layout,
                &BindGroupLayoutEntries::sequential(ShaderStages::VERTEX_FRAGMENT, (uniform_buffer::<G>(false),)),
            ),
            expanded: BindGroupLayoutDescriptor {
                label: Cow::Borrowed(spec.expanded_layout),
                entries: vec![BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::VERTEX,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            },
        }
    }
}

/// Descriptor for one `[hdr][msaa]` variant. The caller's `init_*_pipeline` system queues it.
pub fn particle_pipeline_descriptor(
    spec: &ParticleRasterSpec,
    layouts: &ParticleRasterLayouts,
    shader: &Handle<Shader>,
    hdr: usize,
    msaa: usize,
) -> RenderPipelineDescriptor {
    let format = if hdr == 0 { CORE2D_OVERLAY_SDR_FORMAT } else { TextureFormat::Rgba16Float };
    RenderPipelineDescriptor {
        label: Some(Cow::Borrowed(spec.label)),
        layout: vec![layouts.globals.clone(), layouts.expanded.clone()],
        immediate_size: 0,
        vertex: VertexState {
            shader: shader.clone(),
            entry_point: Some(Cow::Borrowed("vs_main")),
            shader_defs: vec![],
            constants: vec![],
            buffers: vec![],
        },
        fragment: Some(FragmentState {
            shader: shader.clone(),
            entry_point: Some(Cow::Borrowed("fs_main")),
            shader_defs: vec![],
            constants: vec![],
            targets: vec![Some(ColorTargetState {
                format,
                // D-F08 A: additive-leaning hot cores + alpha embers.
                blend: Some(BlendState {
                    color: BlendComponent {
                        src_factor: BlendFactor::SrcAlpha,
                        dst_factor: BlendFactor::One,
                        operation: BlendOperation::Add,
                    },
                    alpha: BlendComponent {
                        src_factor: BlendFactor::One,
                        dst_factor: BlendFactor::OneMinusSrcAlpha,
                        operation: BlendOperation::Add,
                    },
                }),
                write_mask: ColorWrites::ALL,
            })],
        }),
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: Some(DepthStencilState {
            format: CORE_2D_DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(CompareFunction::Always),
            stencil: StencilState {
                front: StencilFaceState::IGNORE,
                back: StencilFaceState::IGNORE,
                read_mask: 0,
                write_mask: 0,
            },
            bias: DepthBiasState {
                constant: spec.depth_bias_constant,
                slope_scale: spec.depth_bias_slope,
                clamp: 0.0,
            },
        }),
        multisample: MultisampleState {
            count: MSAA_SAMPLES[msaa],
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        zero_initialize_workgroup_memory: true,
    }
}

/// One pass's uniform buffer and bind groups. The vertex group is rebuilt only when its buffer changes.
#[derive(Default)]
pub struct ParticleRasterBindings<G: ShaderType + Default> {
    uniform: UniformBuffer<G>,
    globals: Option<BindGroup>,
    vertices: Option<BindGroup>,
    storage_version: u64,
}

impl<G: ShaderType + WriteInto + Default> ParticleRasterBindings<G> {
    pub fn write_globals(
        &mut self,
        spec: &ParticleRasterSpec,
        value: G,
        layouts: &ParticleRasterLayouts,
        device: &RenderDevice,
        queue: &RenderQueue,
        cache: &PipelineCache,
    ) {
        self.uniform.set(value);
        self.uniform.write_buffer(device, queue);
        let Some(resource) = self.uniform.binding() else {
            return;
        };
        self.globals = Some(device.create_bind_group(
            spec.globals_bind_group,
            &cache.get_bind_group_layout(&layouts.globals),
            &[BindGroupEntry { binding: 0, resource }],
        ));
    }

    /// `None` means nothing to draw this frame and drops the vertex group.
    pub fn bind_vertices(
        &mut self,
        spec: &ParticleRasterSpec,
        storage: Option<&GPUBufferEntry>,
        layouts: &ParticleRasterLayouts,
        device: &RenderDevice,
        cache: &PipelineCache,
    ) {
        let Some(storage) = storage else {
            self.vertices = None;
            self.storage_version = 0;
            return;
        };
        if self.storage_version == storage.version && self.vertices.is_some() {
            return;
        }
        self.storage_version = storage.version;
        self.vertices = Some(device.create_bind_group(
            spec.expanded_bind_group,
            &cache.get_bind_group_layout(&layouts.expanded),
            &[BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding { buffer: &storage.buffer, offset: 0, size: None }),
            }],
        ));
    }

    /// Both bind groups, once they exist.
    pub fn ready(&self) -> Option<[&BindGroup; 2]> {
        Some([self.globals.as_ref()?, self.vertices.as_ref()?])
    }
}

/// Open the overlay pass over the existing colour and depth, with the pipeline and bind groups set.
pub fn begin_particle_pass<'a>(
    ctx: &'a mut RenderContext<'_, '_>,
    spec: &ParticleRasterSpec,
    target: &ViewTarget,
    depth: &ViewDepthStencilTexture,
    pipeline: &'a RenderPipeline,
    bind_groups: [&'a BindGroup; 2],
) -> TrackedRenderPass<'a> {
    let mut color = target.get_color_attachment();
    color.ops.load = LoadOp::Load;
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some(spec.label),
        color_attachments: &[Some(color)],
        depth_stencil_attachment: Some(depth.get_attachment(StoreOp::Store)),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_render_pipeline(pipeline);
    for (index, group) in bind_groups.into_iter().enumerate() {
        pass.set_bind_group(index, group, &[]);
    }
    pass
}

/// Clip matrix for particle rasters. Sole owner: [`ExtractedCameraMetrics::view_proj`]
/// (written by `sync_extracted_camera_metrics`). Identity means the tactical camera
/// is not ready — publish no draw instead of clumping particles through a second matrix.
#[inline]
#[must_use]
pub fn particle_view_proj(metrics: &ExtractedCameraMetrics) -> Option<Mat4> {
    (metrics.view_proj != Mat4::IDENTITY).then_some(metrics.view_proj)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_proj_comes_from_extracted_metrics() {
        let metrics = ExtractedCameraMetrics::for_tests(2.0, 0.85);
        assert_ne!(metrics.view_proj, Mat4::IDENTITY);
        assert_eq!(particle_view_proj(&metrics), Some(metrics.view_proj));
    }

    #[test]
    fn identity_metrics_publish_no_view() {
        let metrics = ExtractedCameraMetrics::default();
        assert_eq!(metrics.view_proj, Mat4::IDENTITY);
        assert!(particle_view_proj(&metrics).is_none());
    }

    #[test]
    fn msaa_index_matches_the_table_and_falls_back_to_four_samples() {
        for (i, samples) in MSAA_SAMPLES.into_iter().enumerate() {
            assert_eq!(msaa_index(samples), i);
        }
        assert_eq!(MSAA_SAMPLES[msaa_index(3)], 4);
    }
}
