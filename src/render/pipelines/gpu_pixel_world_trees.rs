//! DX-3 — PixelWorld tree upload, shared cull encoder, and template draw.
//!
//! Fire keeps its own prepare/pass. This adapter owns the tree layout, footprint predicate
//! and `(V, N, 0, 0)` argument writer. CPU chunk meshes stay until [`PixelWorldTreeGpuReady`].

use std::borrow::Cow;

use bevy::core_pipeline::{
    core_3d::{main_opaque_pass_3d, main_transparent_pass_3d},
    schedule::Core3d, Core3dSystems,
};
use bevy::prelude::*;
use bevy::render::{
    extract_component::ExtractComponentPlugin,
    extract_resource::ExtractResourcePlugin,
    render_resource::{
        binding_types::uniform_buffer, BindGroup, BindGroupEntry, BindGroupLayoutDescriptor,
        BindGroupLayoutEntries, BindGroupLayoutEntry, BindingResource, BindingType, BufferBinding,
        BufferBindingType, BufferUsages, CachedComputePipelineId, CachedPipelineState,
        CachedRenderPipelineId, ColorTargetState, ColorWrites, CompareFunction,
        ComputePipelineDescriptor, DepthBiasState, DepthStencilState, DrawIndirectArgs,
        FragmentState, FrontFace, MultisampleState, PipelineCache, PolygonMode,
        PrimitiveState, PrimitiveTopology, RenderPassDescriptor, RenderPipelineDescriptor,
        ShaderStages, ShaderType, StencilState, StoreOp, TextureFormat, UniformBuffer, VertexState,
    },
    renderer::{RenderContext, RenderDevice, RenderGraph, RenderGraphSystems, RenderQueue, ViewQuery},
    view::{ExtractedView, ViewDepthStencilTexture, ViewTarget},
    Render, RenderApp, RenderStartup, RenderSystems,
};

use crate::render::core::gpu_buffer_registry::{
    BufferVisibility, GPUBufferRegistry, RegisteredBufferDescriptor,
    PIXEL_WORLD_TREE_CULLED_BUFFER, PIXEL_WORLD_TREE_CULL_COUNTER_BUFFER,
    PIXEL_WORLD_TREE_INDIRECT_DRAW_BUFFER, PIXEL_WORLD_TREE_INSTANCES_BUFFER,
    PIXEL_WORLD_TREE_SPECIES_BUFFER,
};
use crate::render::pixel_world::PixelWorldCamera;
use crate::render::pixel_world::tree_gpu::{
    GpuTreeInstance, GpuTreeSpecies, PixelWorldTreeGpuFrame, PixelWorldTreeGpuReady,
    TREE_TEMPLATE_VERTS,
};
use crate::render::pipelines::core2d_overlay_order::{core2d_overlay_pipeline_hdr_index, CORE2D_OVERLAY_SDR_FORMAT};
use crate::render::pipelines::particle_raster::{msaa_index, MSAA_SAMPLES};
use crate::render::pipelines::gpu_frustum_cull::{encode_instance_cull, FRUSTUM_INSTANCE_CULL_WGSL};

pub const PIXEL_WORLD_TREE_WGSL: &str = "shaders/cull/pixel_world_tree.wgsl";

#[derive(Clone, Copy, ShaderType)]
struct TreeCullParamsGpu {
    footprint_min: Vec2,
    footprint_max: Vec2,
    instance_count: u32,
    bypass: u32,
    keep: f32,
    verts_per_instance: u32,
}

impl Default for TreeCullParamsGpu {
    fn default() -> Self {
        Self {
            footprint_min: Vec2::ZERO,
            footprint_max: Vec2::ZERO,
            instance_count: 0,
            bypass: 0,
            keep: 1.0,
            verts_per_instance: TREE_TEMPLATE_VERTS,
        }
    }
}

#[derive(Clone, Copy, ShaderType)]
struct TreeDrawGlobals {
    view_proj: Mat4,
    keep: f32,
    still: f32,
    species_count: u32,
    _pad: u32,
    shrub_wh: Vec4,
    young_old_h: Vec4,
    fog: Vec4,
    sky: Vec4,
    sun_dir: Vec4,
}

impl Default for TreeDrawGlobals {
    fn default() -> Self {
        Self {
            view_proj: Mat4::IDENTITY,
            keep: 1.0,
            still: 0.0,
            species_count: 0,
            _pad: 0,
            shrub_wh: Vec4::ONE,
            young_old_h: Vec4::ONE,
            fog: Vec4::new(400.0, 1200.0, 0.0, 0.0),
            sky: Vec4::new(0.62, 0.71, 0.78, 1.0),
            sun_dir: Vec4::new(0.45, 0.64, 0.62, 0.0),
        }
    }
}

#[derive(Resource)]
struct TreeCullPipeline {
    layout: BindGroupLayoutDescriptor,
    cull_pipeline: CachedComputePipelineId,
    finalize_pipeline: CachedComputePipelineId,
}

#[derive(Resource)]
struct TreeDrawPipeline {
    globals_layout: BindGroupLayoutDescriptor,
    trees_layout: BindGroupLayoutDescriptor,
    species_layout: BindGroupLayoutDescriptor,
    /// By target format (SDR, HDR), then sample count.
    pipelines: [[CachedRenderPipelineId; 4]; 2],
}

#[derive(Resource, Default)]
struct TreeCullBindGpu {
    params: UniformBuffer<TreeCullParamsGpu>,
    bind_group: Option<BindGroup>,
    uploaded_revision: Option<u64>,
}

#[derive(Resource, Default)]
struct TreeDrawBindGpu {
    globals: UniformBuffer<TreeDrawGlobals>,
    globals_bg: Option<BindGroup>,
    trees_bg: Option<BindGroup>,
    species_bg: Option<BindGroup>,
    culled_version: u64,
    species_version: u64,
}

#[derive(Resource, Default)]
struct TreeGpuPassReady {
    ready: bool,
}

pub fn register_pixel_world_tree_gpu(app: &mut App) {
    app.init_resource::<PixelWorldTreeGpuFrame>()
        .init_resource::<PixelWorldTreeGpuReady>()
        .add_plugins(ExtractResourcePlugin::<PixelWorldTreeGpuFrame>::default())
        .add_plugins(ExtractComponentPlugin::<PixelWorldCamera>::default());

    let ready = app.world().resource::<PixelWorldTreeGpuReady>().clone();
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    use bevy::render::GpuResourceAppExt;
    render_app
        .insert_resource(ready)
        .init_gpu_resource::<GPUBufferRegistry>()
        .init_resource::<TreeCullBindGpu>()
        .init_resource::<TreeDrawBindGpu>()
        .init_resource::<TreeGpuPassReady>()
        .init_resource::<PixelWorldTreeGpuFrame>()
        .add_systems(RenderStartup, (init_tree_cull_pipeline, init_tree_draw_pipeline))
        .add_systems(
            Render,
            (
                upload_tree_gpu_storage,
                prepare_tree_cull_bind_groups.after(upload_tree_gpu_storage),
                prepare_tree_draw_bind_groups.after(prepare_tree_cull_bind_groups),
            )
                .in_set(RenderSystems::PrepareBindGroups),
        )
        .add_systems(
            RenderGraph,
            (ensure_tree_gpu_ready, tree_frustum_cull_pass.after(ensure_tree_gpu_ready))
                .chain()
                .in_set(RenderGraphSystems::Render)
                // The indirect count is zeroed each frame, so drawing first draws no trees.
                .before(bevy::core_pipeline::schedule::camera_driver),
        )
        .add_systems(
            Core3d,
            pixel_world_tree_draw_pass
                .in_set(Core3dSystems::MainPass)
                .after(main_opaque_pass_3d)
                .before(main_transparent_pass_3d),
        );
}

fn storage_entry(binding: u32, read_only: bool) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn init_tree_cull_pipeline(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    pipeline_cache: Res<PipelineCache>,
) {
    let layout = BindGroupLayoutDescriptor {
        label: Cow::Borrowed("pixel_world_tree_cull_layout"),
        entries: vec![
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: Some(TreeCullParamsGpu::min_size()),
                },
                count: None,
            },
            storage_entry(1, true),
            storage_entry(2, false),
            storage_entry(3, false),
            storage_entry(4, false),
        ],
    };
    let shader = asset_server.load(FRUSTUM_INSTANCE_CULL_WGSL);
    let cull_pipeline = pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
        label: Some("pixel_world_tree_cull_compact".into()),
        layout: vec![layout.clone()],
        shader: shader.clone(),
        shader_defs: vec![],
        entry_point: Some(Cow::Borrowed("tree_cull_compact")),
        zero_initialize_workgroup_memory: false,
        ..default()
    });
    let finalize_pipeline = pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
        label: Some("pixel_world_tree_cull_finalize".into()),
        layout: vec![layout.clone()],
        shader,
        shader_defs: vec![],
        entry_point: Some(Cow::Borrowed("tree_finalize_indirect")),
        zero_initialize_workgroup_memory: false,
        ..default()
    });
    commands.insert_resource(TreeCullPipeline {
        layout,
        cull_pipeline,
        finalize_pipeline,
    });
}

fn init_tree_draw_pipeline(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    pipeline_cache: Res<PipelineCache>,
) {
    let globals_layout = BindGroupLayoutDescriptor::new(
        "pixel_world_tree_globals",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::VERTEX_FRAGMENT,
            (uniform_buffer::<TreeDrawGlobals>(false),),
        ),
    );
    let trees_layout = BindGroupLayoutDescriptor {
        label: Cow::Borrowed("pixel_world_tree_instances"),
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
    let species_layout = BindGroupLayoutDescriptor {
        label: Cow::Borrowed("pixel_world_tree_species"),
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
    let shader = asset_server.load(PIXEL_WORLD_TREE_WGSL);
    let descriptor = |format, count| RenderPipelineDescriptor {
        label: Some(Cow::Borrowed("pixel_world_tree_draw")),
        layout: vec![
            globals_layout.clone(),
            trees_layout.clone(),
            species_layout.clone(),
        ],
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
                blend: None,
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
            format: TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(CompareFunction::Greater),
            stencil: StencilState::default(),
            bias: DepthBiasState::default(),
        }),
        multisample: MultisampleState {
            count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        zero_initialize_workgroup_memory: true,
    };
    let pipelines = [CORE2D_OVERLAY_SDR_FORMAT, TextureFormat::Rgba16Float]
        .map(|format| MSAA_SAMPLES.map(|count| pipeline_cache.queue_render_pipeline(descriptor(format, count))));
    commands.insert_resource(TreeDrawPipeline {
        globals_layout,
        trees_layout,
        species_layout,
        pipelines,
    });
}

fn tree_reserve_rows(n: usize) -> usize {
    (n + n / 4).max(64)
}

fn upload_tree_gpu_storage(
    mut bind: ResMut<TreeCullBindGpu>,
    frame: Option<Res<PixelWorldTreeGpuFrame>>,
    mut registry: ResMut<GPUBufferRegistry>,
    render_device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let Some(frame) = frame else {
        return;
    };
    if bind.uploaded_revision == Some(frame.revision)
        && registry.get(PIXEL_WORLD_TREE_INSTANCES_BUFFER).is_some()
    {
        return;
    }
    let stride = std::mem::size_of::<GpuTreeInstance>() as u32;
    let _ = registry.upload_pod_slice(
        &render_device,
        &queue,
        RegisteredBufferDescriptor {
            id: PIXEL_WORLD_TREE_INSTANCES_BUFFER,
            size_bytes: 0,
            usage: BufferUsages::COPY_DST | BufferUsages::STORAGE,
            visibility: BufferVisibility::RenderAndCompute,
            stride,
        },
        tree_reserve_rows(frame.rows.len()),
        frame.rows.as_slice(),
        frame.revision,
    );
    let _ = registry.upload_pod_slice(
        &render_device,
        &queue,
        RegisteredBufferDescriptor {
            id: PIXEL_WORLD_TREE_CULLED_BUFFER,
            size_bytes: 0,
            usage: BufferUsages::COPY_DST | BufferUsages::STORAGE,
            visibility: BufferVisibility::RenderAndCompute,
            stride,
        },
        tree_reserve_rows(frame.rows.len()),
        &[] as &[GpuTreeInstance],
        frame.revision,
    );
    let species_stride = std::mem::size_of::<GpuTreeSpecies>() as u32;
    let species = if frame.species.is_empty() {
        vec![GpuTreeSpecies::default()]
    } else {
        frame.species.as_ref().clone()
    };
    let _ = registry.upload_pod_slice(
        &render_device,
        &queue,
        RegisteredBufferDescriptor {
            id: PIXEL_WORLD_TREE_SPECIES_BUFFER,
            size_bytes: 0,
            usage: BufferUsages::COPY_DST | BufferUsages::STORAGE,
            visibility: BufferVisibility::RenderOnly,
            stride: species_stride,
        },
        species.len().max(1),
        &species,
        frame.revision,
    );
    bind.uploaded_revision = Some(frame.revision);
}

fn prepare_tree_cull_bind_groups(
    pipeline: Option<Res<TreeCullPipeline>>,
    frame: Res<PixelWorldTreeGpuFrame>,
    mut registry: ResMut<GPUBufferRegistry>,
    mut bind: ResMut<TreeCullBindGpu>,
    render_device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    pipeline_cache: Res<PipelineCache>,
) {
    let Some(pipeline) = pipeline else {
        return;
    };
    let count = frame.rows.len() as u32;
    let zero_indirect = DrawIndirectArgs {
        vertex_count: 0,
        instance_count: 0,
        first_vertex: 0,
        first_instance: 0,
    };
    let _ = registry.upload_pod_slice(
        &render_device,
        &queue,
        RegisteredBufferDescriptor {
            id: PIXEL_WORLD_TREE_INDIRECT_DRAW_BUFFER,
            size_bytes: 256,
            usage: BufferUsages::COPY_DST | BufferUsages::STORAGE | BufferUsages::INDIRECT,
            visibility: BufferVisibility::RenderAndCompute,
            stride: std::mem::size_of::<DrawIndirectArgs>() as u32,
        },
        1,
        &[zero_indirect],
        0,
    );
    let zero_counter = 0u32;
    let _ = registry.upload_pod_slice(
        &render_device,
        &queue,
        RegisteredBufferDescriptor {
            id: PIXEL_WORLD_TREE_CULL_COUNTER_BUFFER,
            size_bytes: 256,
            usage: BufferUsages::COPY_DST | BufferUsages::STORAGE,
            visibility: BufferVisibility::ComputeOnly,
            stride: 4,
        },
        1,
        &[zero_counter],
        0,
    );

    let Some(src) = registry.get(PIXEL_WORLD_TREE_INSTANCES_BUFFER) else {
        bind.bind_group = None;
        return;
    };
    let Some(dst) = registry.get(PIXEL_WORLD_TREE_CULLED_BUFFER) else {
        bind.bind_group = None;
        return;
    };
    let Some(indirect) = registry.get(PIXEL_WORLD_TREE_INDIRECT_DRAW_BUFFER) else {
        bind.bind_group = None;
        return;
    };
    let Some(counter) = registry.get(PIXEL_WORLD_TREE_CULL_COUNTER_BUFFER) else {
        bind.bind_group = None;
        return;
    };

    bind.params.set(TreeCullParamsGpu {
        footprint_min: frame.footprint_min,
        footprint_max: frame.footprint_max,
        instance_count: count,
        bypass: u32::from(!frame.cull),
        keep: frame.keep,
        verts_per_instance: TREE_TEMPLATE_VERTS,
    });
    bind.params.write_buffer(&render_device, &queue);
    let Some(params_binding) = bind.params.binding() else {
        bind.bind_group = None;
        return;
    };
    let layout = pipeline_cache.get_bind_group_layout(&pipeline.layout);
    bind.bind_group = Some(render_device.create_bind_group(
        Some("pixel_world_tree_cull_bg"),
        &layout,
        &[
            BindGroupEntry {
                binding: 0,
                resource: params_binding,
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: &src.buffer,
                    offset: 0,
                    size: None,
                }),
            },
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: &dst.buffer,
                    offset: 0,
                    size: None,
                }),
            },
            BindGroupEntry {
                binding: 3,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: &indirect.buffer,
                    offset: 0,
                    size: None,
                }),
            },
            BindGroupEntry {
                binding: 4,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: &counter.buffer,
                    offset: 0,
                    size: None,
                }),
            },
        ],
    ));
}

fn prepare_tree_draw_bind_groups(
    pipeline: Option<Res<TreeDrawPipeline>>,
    frame: Res<PixelWorldTreeGpuFrame>,
    registry: Res<GPUBufferRegistry>,
    mut bind: ResMut<TreeDrawBindGpu>,
    render_device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    pipeline_cache: Res<PipelineCache>,
) {
    let Some(pipeline) = pipeline else {
        return;
    };
    bind.globals.set(TreeDrawGlobals {
        view_proj: Mat4::IDENTITY,
        keep: frame.keep,
        still: if frame.still { 1.0 } else { 0.0 },
        species_count: frame.species.len() as u32,
        shrub_wh: frame.shrub_wh,
        young_old_h: frame.young_old_h,
        ..default()
    });
    bind.globals.write_buffer(&render_device, &queue);
    let Some(globals_binding) = bind.globals.binding() else {
        return;
    };
    let globals_layout = pipeline_cache.get_bind_group_layout(&pipeline.globals_layout);
    bind.globals_bg = Some(render_device.create_bind_group(
        Some("pixel_world_tree_globals_bg"),
        &globals_layout,
        &[BindGroupEntry {
            binding: 0,
            resource: globals_binding,
        }],
    ));

    if let Some(culled) = registry.get(PIXEL_WORLD_TREE_CULLED_BUFFER) {
        if bind.culled_version != culled.version || bind.trees_bg.is_none() {
            let layout = pipeline_cache.get_bind_group_layout(&pipeline.trees_layout);
            bind.trees_bg = Some(render_device.create_bind_group(
                Some("pixel_world_tree_instances_bg"),
                &layout,
                &[BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: &culled.buffer,
                        offset: 0,
                        size: None,
                    }),
                }],
            ));
            bind.culled_version = culled.version;
        }
    }
    if let Some(species) = registry.get(PIXEL_WORLD_TREE_SPECIES_BUFFER) {
        if bind.species_version != species.version || bind.species_bg.is_none() {
            let layout = pipeline_cache.get_bind_group_layout(&pipeline.species_layout);
            bind.species_bg = Some(render_device.create_bind_group(
                Some("pixel_world_tree_species_bg"),
                &layout,
                &[BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: &species.buffer,
                        offset: 0,
                        size: None,
                    }),
                }],
            ));
            bind.species_version = species.version;
        }
    }
}

fn ensure_tree_gpu_ready(
    cull: Option<Res<TreeCullPipeline>>,
    draw: Option<Res<TreeDrawPipeline>>,
    cache: Res<PipelineCache>,
    bind: Res<TreeCullBindGpu>,
    draw_bind: Res<TreeDrawBindGpu>,
    ready_flag: Res<PixelWorldTreeGpuReady>,
    mut ready: ResMut<TreeGpuPassReady>,
) {
    let cull_ok = cull.as_ref().is_some_and(|p| {
        matches!(
            cache.get_compute_pipeline_state(p.cull_pipeline),
            CachedPipelineState::Ok(_)
        ) && matches!(
            cache.get_compute_pipeline_state(p.finalize_pipeline),
            CachedPipelineState::Ok(_)
        )
    });
    let draw_ok = draw.as_ref().is_some_and(|p| {
        // The world camera draws without multisampling, to either format.
        p.pipelines
            .iter()
            .all(|by_samples| matches!(cache.get_render_pipeline_state(by_samples[0]), CachedPipelineState::Ok(_)))
    });
    ready.ready = cull_ok && draw_ok && bind.bind_group.is_some() && draw_bind.trees_bg.is_some();
    ready_flag.set(ready.ready);
}

fn tree_frustum_cull_pass(world: &World, mut ctx: RenderContext) {
    let ready = world.resource::<TreeGpuPassReady>();
    if !ready.ready {
        return;
    }
    let frame = world.resource::<PixelWorldTreeGpuFrame>();
    if !frame.active {
        return;
    }
    let bind = world.resource::<TreeCullBindGpu>();
    let Some(bg) = bind.bind_group.as_ref() else {
        return;
    };
    let pipeline = world.resource::<TreeCullPipeline>();
    let cache = world.resource::<PipelineCache>();
    let Some(cull_pl) = cache.get_compute_pipeline(pipeline.cull_pipeline) else {
        return;
    };
    let Some(fin_pl) = cache.get_compute_pipeline(pipeline.finalize_pipeline) else {
        return;
    };
    encode_instance_cull(
        &mut ctx,
        "pixel_world_tree_cull",
        bg,
        cull_pl,
        fin_pl,
        frame.rows.len() as u32,
    );
}

fn pixel_world_tree_draw_pass(
    view: ViewQuery<(
        &ExtractedView,
        &ViewTarget,
        &ViewDepthStencilTexture,
        &Msaa,
        Has<PixelWorldCamera>,
    )>,
    ready: Res<TreeGpuPassReady>,
    frame: Res<PixelWorldTreeGpuFrame>,
    pipeline_res: Res<TreeDrawPipeline>,
    cache: Res<PipelineCache>,
    mut bind: ResMut<TreeDrawBindGpu>,
    registry: Res<GPUBufferRegistry>,
    render_device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut ctx: RenderContext,
) {
    let (extracted_view, view_target, depth, msaa, host) = view.into_inner();
    if !host || !ready.ready || !frame.active {
        return;
    }
    let hdr = core2d_overlay_pipeline_hdr_index(extracted_view.target_format);
    let pipeline = pipeline_res.pipelines[hdr][msaa_index(msaa.samples())];
    if let CachedPipelineState::Err(e) = cache.get_render_pipeline_state(pipeline) {
        let detail = format!("{e:?}");
        if !detail.contains("ShaderNotLoaded") && !detail.contains("ShaderImportNotYetAvailable") {
            bevy::log::error!("pixel_world_tree pipeline ({PIXEL_WORLD_TREE_WGSL}): {e}");
        }
        return;
    }
    let Some(pl) = cache.get_render_pipeline(pipeline) else {
        return;
    };
    let clip_from_world =
        extracted_view.clip_from_view * extracted_view.world_from_view.to_matrix().inverse();
    bind.globals.set(TreeDrawGlobals {
        view_proj: clip_from_world,
        keep: frame.keep,
        still: if frame.still { 1.0 } else { 0.0 },
        species_count: frame.species.len() as u32,
        shrub_wh: frame.shrub_wh,
        young_old_h: frame.young_old_h,
        ..default()
    });
    bind.globals.write_buffer(&render_device, &queue);
    let (Some(bg0), Some(bg1), Some(bg2)) = (
        bind.globals_bg.as_ref(),
        bind.trees_bg.as_ref(),
        bind.species_bg.as_ref(),
    ) else {
        return;
    };
    let Some(indirect) = registry.get(PIXEL_WORLD_TREE_INDIRECT_DRAW_BUFFER) else {
        return;
    };

    // Bevy clears sky on the first attachment request and loads on subsequent passes.
    // Overriding the first clear leaves old terrain outside the map after zooming out.
    let color = view_target.get_color_attachment();
    let depth_stencil = Some(depth.get_attachment(StoreOp::Store));
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("pixel_world_tree_draw"),
        color_attachments: &[Some(color)],
        depth_stencil_attachment: depth_stencil,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_render_pipeline(pl);
    pass.set_bind_group(0, bg0, &[]);
    pass.set_bind_group(1, bg1, &[]);
    pass.set_bind_group(2, bg2, &[]);
    pass.draw_indirect(&indirect.buffer, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_cull_params_are_two_vec4_lanes() {
        assert_eq!(TreeCullParamsGpu::min_size().get(), 32);
    }

    #[test]
    fn tree_shader_exports_template_draw() {
        let src = include_str!("../../../assets/shaders/cull/pixel_world_tree.wgsl");
        assert!(src.contains("fn vs_main"));
        assert!(src.contains("fn fs_main"));
        assert!(src.contains("world_base_rank"));
        assert!(src.contains("chunk_aabb"));
        assert!(src.contains("return globals.shrub_wh.zw;"));
        assert!(src.contains("return globals.young_old_h.xy;"));
        assert!(!src.contains("young_old_h.yz"));
    }

    #[test]
    fn tree_cull_specialization_keeps_fire_abi_in_source() {
        let src = include_str!("../../../assets/shaders/cull/frustum_instance_cull.wgsl");
        assert!(!src.lines().any(|line| line.trim_start().starts_with('#')));
        assert!(src.contains("fn tree_cull_compact("));
        assert!(src.contains("fn tree_finalize_indirect("));
        assert!(src.contains("overlaps_aabb"));
        assert!(src.contains("binding(5)"));
        assert!(src.contains("sphere_inside"));
    }
}
