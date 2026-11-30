//! RND-02 GPU-C.2 — vegetation flat layer: one `draw(0..6, 0..N)` from storage quads
//! ([`VEG_QUAD_INSTANCES_BUFFER`]) + globals uniform. Core2d overlay pass, first in the chain
//! ([`Core2dOverlaySet::Vegetation`]). Same host gate as the other overlay passes
//! ([`TileDebugRenderHost`] on the RTT map camera). Wash LOD stays a `Mesh2d`.

use std::borrow::Cow;

use bevy::asset::AssetServer;
use bevy::core_pipeline::{Core2d, core_2d::CORE_2D_DEPTH_FORMAT};
use bevy::prelude::*;
use bevy::render::{
    render_resource::{
        binding_types::uniform_buffer,
        BindGroup, BlendState, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntries,
        BindGroupLayoutEntry, BindingResource, BindingType, BufferBinding, BufferBindingType,
        CachedPipelineState, CachedRenderPipelineId, ColorTargetState, ColorWrites,
        CompareFunction, DepthBiasState, DepthStencilState, FragmentState, FrontFace, LoadOp,
        MultisampleState, PipelineCache, PolygonMode, PrimitiveState, PrimitiveTopology,
        RenderPassDescriptor, RenderPipelineDescriptor, ShaderStages, ShaderType,
        StencilFaceState, StencilState, StoreOp, TextureFormat, UniformBuffer, VertexState,
    },
    renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery},
    view::{ExtractedView, Msaa, ViewDepthStencilTexture, ViewTarget},
    Render, RenderApp, RenderStartup, RenderSystems,
};

use crate::gui::TileDebugRenderHost;
use crate::render::core::gpu_buffer_registry::{GPUBufferRegistry, VEG_QUAD_INSTANCES_BUFFER};
use crate::render::extraction::extracted_camera_metrics::ExtractedCameraMetrics;
use crate::render::pipelines::core2d_overlay_order::{
    core2d_overlay_pipeline_hdr_index, Core2dOverlaySet, CORE2D_OVERLAY_SDR_FORMAT,
};
use crate::render::pipelines::gpu_veg_quad_buffer::prepare_veg_quad_instance_storage;

pub const VEG_INSTANCE_DRAW_WGSL: &str = "shaders/veg/veg_instance_draw.wgsl";

const MSAA_SAMPLES: [u32; 4] = [1, 2, 4, 8];

#[inline]
fn msaa_index(samples: u32) -> usize {
    match samples {
        1 => 0,
        2 => 1,
        4 => 2,
        8 => 3,
        _ => 2,
    }
}

/// Uniform for `veg_instance_draw.wgsl` group 0 (std140: mat4 + 4 × u32 lane).
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct VegDrawGlobals {
    pub view_proj: Mat4,
    pub quad_count: u32,
    pub _pad0: u32,
    pub _pad1: u32,
    pub _pad2: u32,
}

#[derive(Resource)]
struct VegInstancedPipeline {
    globals_layout: BindGroupLayoutDescriptor,
    instances_layout: BindGroupLayoutDescriptor,
    /// `[LDR=0 / HDR=1][msaa 1,2,4,8]`
    pipelines: [[CachedRenderPipelineId; 4]; 2],
}

#[derive(Resource, Default)]
struct VegInstancedBindGpu {
    uniform: UniformBuffer<VegDrawGlobals>,
    bind_group_0: Option<BindGroup>,
    bind_group_1: Option<BindGroup>,
    storage_version: u64,
    quad_count: u32,
}

pub fn register_veg_instanced_draw(app: &mut App) {
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };

    render_app
        .init_resource::<VegInstancedBindGpu>()
        .add_systems(RenderStartup, init_veg_instanced_pipeline)
        .add_systems(
            Render,
            prepare_veg_instanced_bind_groups
                .after(prepare_veg_quad_instance_storage)
                .in_set(RenderSystems::PrepareBindGroups),
        )
        .add_systems(Core2d, veg_instanced_pass.in_set(Core2dOverlaySet::Vegetation));
}

fn init_veg_instanced_pipeline(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    pipeline_cache: Res<PipelineCache>,
) {
    let globals_layout = BindGroupLayoutDescriptor::new(
        "veg_globals_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::VERTEX,
            (uniform_buffer::<VegDrawGlobals>(false),),
        ),
    );
    let instances_layout = BindGroupLayoutDescriptor {
        label: Cow::Borrowed("veg_instances_layout"),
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
    };

    let shader = asset_server.load(VEG_INSTANCE_DRAW_WGSL);

    let pipelines = std::array::from_fn(|hdr| {
        let fmt = if hdr == 0 {
            CORE2D_OVERLAY_SDR_FORMAT
        } else {
            TextureFormat::Rgba16Float
        };
        std::array::from_fn(|si| {
            let samples = MSAA_SAMPLES[si];
            let desc = RenderPipelineDescriptor {
                label: Some(Cow::Borrowed("veg_instanced")),
                layout: vec![globals_layout.clone(), instances_layout.clone()],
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
                        format: fmt,
                        blend: Some(BlendState::ALPHA_BLENDING),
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
                    bias: DepthBiasState::default(),
                }),
                multisample: MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                zero_initialize_workgroup_memory: true,
            };
            pipeline_cache.queue_render_pipeline(desc)
        })
    });

    commands.insert_resource(VegInstancedPipeline {
        globals_layout,
        instances_layout,
        pipelines,
    });
}

/// Globals come from the already-extracted [`ExtractedCameraMetrics::view_proj`] (single camera
/// authority); the quad count is the registry's active row count, so the draw can never run past
/// the uploaded rows.
fn prepare_veg_instanced_bind_groups(
    metrics: Option<Res<ExtractedCameraMetrics>>,
    pipeline: Res<VegInstancedPipeline>,
    registry: Res<GPUBufferRegistry>,
    mut bind_gpu: ResMut<VegInstancedBindGpu>,
    render_device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    pipeline_cache: Res<PipelineCache>,
) {
    let storage = registry.get(VEG_QUAD_INSTANCES_BUFFER);
    let view_proj = metrics
        .as_deref()
        .map(|m| m.view_proj)
        .filter(|vp| *vp != Mat4::IDENTITY);
    let quad_count = match (view_proj, storage) {
        (Some(_), Some(s)) => s.active_rows,
        _ => 0,
    };
    bind_gpu.quad_count = quad_count;
    bind_gpu.uniform.set(VegDrawGlobals {
        view_proj: view_proj.unwrap_or(Mat4::IDENTITY),
        quad_count,
        ..Default::default()
    });
    bind_gpu.uniform.write_buffer(&render_device, &queue);

    let globals_layout = pipeline_cache.get_bind_group_layout(&pipeline.globals_layout);
    let Some(globals_binding) = bind_gpu.uniform.binding() else {
        return;
    };
    bind_gpu.bind_group_0 = Some(render_device.create_bind_group(
        "veg_globals_bind_group",
        &globals_layout,
        &[BindGroupEntry {
            binding: 0,
            resource: globals_binding,
        }],
    ));

    let Some(storage) = storage else {
        bind_gpu.bind_group_1 = None;
        bind_gpu.storage_version = 0;
        return;
    };

    if bind_gpu.storage_version == storage.version && bind_gpu.bind_group_1.is_some() {
        return;
    }

    bind_gpu.storage_version = storage.version;
    let instances_layout = pipeline_cache.get_bind_group_layout(&pipeline.instances_layout);
    bind_gpu.bind_group_1 = Some(render_device.create_bind_group(
        "veg_instances_bind_group",
        &instances_layout,
        &[BindGroupEntry {
            binding: 0,
            resource: BindingResource::Buffer(BufferBinding {
                buffer: &storage.buffer,
                offset: 0,
                size: None,
            }),
        }],
    ));
}

fn veg_instanced_pass(
    world: &World,
    view: ViewQuery<(
        &ExtractedView,
        &ViewTarget,
        &ViewDepthStencilTexture,
        &Msaa,
        Has<TileDebugRenderHost>,
    )>,
    mut ctx: RenderContext,
) {
    let (extracted_view, view_target, depth, msaa, host) = view.into_inner();
    if !host {
        return;
    }
    let bind = world.resource::<VegInstancedBindGpu>();
    if bind.quad_count == 0 {
        return;
    }
    let Some(bg0) = bind.bind_group_0.as_ref() else {
        return;
    };
    let Some(bg1) = bind.bind_group_1.as_ref() else {
        return;
    };

    let pipeline_res = world.resource::<VegInstancedPipeline>();
    let cache = world.resource::<PipelineCache>();
    let hdr = core2d_overlay_pipeline_hdr_index(extracted_view.target_format);
    let si = msaa_index(msaa.samples());
    let pipeline_id = pipeline_res.pipelines[hdr][si];
    if let CachedPipelineState::Err(e) = cache.get_render_pipeline_state(pipeline_id) {
        let detail = format!("{e:?}");
        if !detail.contains("ShaderNotLoaded") && !detail.contains("ShaderImportNotYetAvailable") {
            panic!("veg_instanced pipeline ({VEG_INSTANCE_DRAW_WGSL}): {e}");
        }
        return;
    }
    let Some(pl) = cache.get_render_pipeline(pipeline_id) else {
        return;
    };

    let mut color = view_target.get_color_attachment();
    color.ops.load = LoadOp::Load;
    let depth_stencil = Some(depth.get_attachment(StoreOp::Store));

    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("veg_instanced"),
        color_attachments: &[Some(color)],
        depth_stencil_attachment: depth_stencil,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });

    pass.set_render_pipeline(pl);
    pass.set_bind_group(0, bg0, &[]);
    pass.set_bind_group(1, bg1, &[]);
    pass.draw(0..6, 0..bind.quad_count);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn veg_draw_globals_std140_size_matches_wgsl_struct() {
        // mat4x4<f32> (64) + 4 × u32 (16) = 80, same as the WGSL `Globals`.
        assert_eq!(VegDrawGlobals::min_size().get(), 80);
    }

    #[test]
    fn shader_asset_exists_and_declares_entry_points() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets").join(VEG_INSTANCE_DRAW_WGSL);
        let src = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
        assert!(src.contains("fn vs_main") && src.contains("fn fs_main"));
        assert!(src.contains("@group(1) @binding(0)") && src.contains("var<storage, read> quads"));
        assert!(src.contains("center_half") && src.contains("quad_count"));
    }
}
