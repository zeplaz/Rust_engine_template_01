//! GPU instance draw for repeated PixelWorld site windows and equipment boxes.
//!
//! The CPU site mesh stays until [`PixelWorldSiteGpuReady`]. Compute writes visible indices and an indirect draw count.

#[path = "site_visibility.rs"]
mod site_visibility;
use site_visibility::SiteVisibilityPipeline;
use std::{borrow::Cow, sync::Arc};

use bevy::core_pipeline::{
    core_3d::{main_opaque_pass_3d, main_transparent_pass_3d},
    schedule::Core3d,
    Core3dSystems,
};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::{
    extract_resource::ExtractResourcePlugin,
    render_resource::{
        binding_types::uniform_buffer, BindGroup, BindGroupEntry, BindGroupLayoutDescriptor,
        BindGroupLayoutEntries, BindGroupLayoutEntry, BindingType, Buffer, BufferBindingType,
        BufferUsages, CachedPipelineState, CachedRenderPipelineId, ColorTargetState, ColorWrites,
        CompareFunction, DepthBiasState, DepthStencilState, FragmentState, FrontFace,
        MultisampleState, PipelineCache, PolygonMode, PrimitiveState, PrimitiveTopology,
        RenderPassDescriptor, RenderPipelineDescriptor, ShaderStages, ShaderType, StencilState,
        StoreOp, TextureFormat, UniformBuffer, VertexState,
    },
    renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery},
    view::{ExtractedView, ViewDepthStencilTexture, ViewTarget},
    Render, RenderApp, RenderStartup, RenderSystems,
};

use crate::render::core::gpu_buffer_registry::{
    BufferVisibility, GPUBufferRegistry, RegisteredBufferDescriptor,
    PIXEL_WORLD_SITE_INSTANCES_BUFFER, SITE_DRAW_ARGS, SITE_LIGHTS, SITE_VISIBLE_INDICES,
};
use crate::render::pipelines::core2d_overlay_order::{core2d_overlay_pipeline_hdr_index, CORE2D_OVERLAY_SDR_FORMAT};
use crate::render::pipelines::particle_raster::{msaa_index, MSAA_SAMPLES};
use crate::render::pixel_world::site_gpu::{
    GpuSiteInstance, PixelWorldSiteGpuFrame, PixelWorldSiteGpuReady,
};
use crate::render::pixel_world::PixelWorldCamera;

const SITE_TEMPLATE_VERTS_BOX: u32 = 30;
pub const PIXEL_WORLD_SITE_WGSL: &str = "shaders/cull/pixel_world_site.wgsl";

#[derive(Clone, Copy, ShaderType, Default)]
struct SiteDrawGlobals {
    view_proj: Mat4,
}

#[derive(Resource)]
struct SiteDrawPipeline {
    globals_layout: BindGroupLayoutDescriptor,
    instances_layout: BindGroupLayoutDescriptor,
    /// By target format (SDR, HDR), then sample count.
    pipelines: [[CachedRenderPipelineId; 4]; 2],
}

/// The culling and the drawing pipeline of the site pass.
#[derive(SystemParam)]
struct SitePipelines<'w> {
    draw: Option<Res<'w, SiteDrawPipeline>>,
    visibility: Option<Res<'w, SiteVisibilityPipeline>>,
}

#[derive(Resource, Default)]
struct SiteDrawBindGpu {
    globals_bg: Option<BindGroup>,
    daylight: UniformBuffer<Vec4>,
    last_daylight: Option<Vec4>,
    instances_bg: Option<BindGroup>,
    versions: [u64; 4],
    resident: Option<Arc<Vec<GpuSiteInstance>>>,
    light_revision: Option<u64>,
    buffers: Option<[Buffer; 3]>,
    last_view: Option<Mat4>,
}

pub fn register_pixel_world_site_gpu(app: &mut App) {
    app.init_resource::<PixelWorldSiteGpuFrame>()
        .init_resource::<PixelWorldSiteGpuReady>()
        .add_plugins(ExtractResourcePlugin::<PixelWorldSiteGpuFrame>::default());

    let ready = app.world().resource::<PixelWorldSiteGpuReady>().clone();
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    use bevy::render::GpuResourceAppExt;
    site_visibility::register(render_app);
    render_app
        .insert_resource(ready)
        .init_gpu_resource::<GPUBufferRegistry>()
        .init_resource::<SiteDrawBindGpu>()
        .init_resource::<PixelWorldSiteGpuFrame>()
        .add_systems(RenderStartup, init_site_draw_pipeline)
        .add_systems(
            Render,
            (
                upload_site_gpu_storage,
                prepare_site_draw_bind_groups.after(upload_site_gpu_storage),
            )
                .in_set(RenderSystems::PrepareBindGroups),
        )
        .add_systems(
            Core3d,
            pixel_world_site_draw_pass
                .in_set(Core3dSystems::MainPass)
                .after(main_opaque_pass_3d)
                .before(main_transparent_pass_3d),
        );
}

fn init_site_draw_pipeline(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    pipeline_cache: Res<PipelineCache>,
) {
    let globals_layout = BindGroupLayoutDescriptor::new(
        "pixel_world_site_globals",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::VERTEX_FRAGMENT,
            (
                uniform_buffer::<SiteDrawGlobals>(false),
                uniform_buffer::<Vec4>(false),
            ),
        ),
    );
    let instances_layout = BindGroupLayoutDescriptor {
        label: Cow::Borrowed("pixel_world_site_instances"),
        entries: (0..3)
            .map(|binding| BindGroupLayoutEntry {
                binding,
                visibility: ShaderStages::VERTEX,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            })
            .collect(),
    };
    let shader = asset_server.load(PIXEL_WORLD_SITE_WGSL);
    let descriptor = |format, count| RenderPipelineDescriptor {
        label: Some(Cow::Borrowed("pixel_world_site_draw")),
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
    commands.insert_resource(SiteDrawPipeline {
        globals_layout,
        instances_layout,
        pipelines,
    });
}

fn site_reserve_rows(n: usize) -> usize {
    (n + n / 4).max(64)
}

fn upload_site_gpu_storage(
    mut bind: ResMut<SiteDrawBindGpu>,
    frame: Option<Res<PixelWorldSiteGpuFrame>>,
    mut registry: ResMut<GPUBufferRegistry>,
    render_device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let Some(frame) = frame else {
        return;
    };
    let daylight = Vec4::from_array(frame.daylight);
    if bind.last_daylight != Some(daylight) {
        bind.daylight.set(daylight);
        bind.daylight.write_buffer(&render_device, &queue);
        bind.last_daylight = Some(daylight);
    }
    let storage = BufferUsages::STORAGE;
    let copy = storage | BufferUsages::COPY_DST;
    let rows = site_reserve_rows(frame.rows.len());
    let specs = [
        (
            PIXEL_WORLD_SITE_INSTANCES_BUFFER,
            std::mem::size_of::<GpuSiteInstance>(),
            rows,
            copy,
        ),
        (SITE_VISIBLE_INDICES, 4, rows, storage),
        (SITE_DRAW_ARGS, 16, 1, copy | BufferUsages::INDIRECT),
        (SITE_LIGHTS, 16, site_reserve_rows(frame.lights.len()), copy),
    ];
    let mut versions = [0; 4];
    for (slot, (id, stride, capacity, usage)) in specs.into_iter().enumerate() {
        let desc = RegisteredBufferDescriptor {
            id,
            size_bytes: (stride * capacity) as u64,
            usage,
            visibility: if id == SITE_LIGHTS {
                BufferVisibility::RenderOnly
            } else {
                BufferVisibility::RenderAndCompute
            },
            stride: stride as u32,
        };
        if registry.ensure_capacity(&render_device, desc).is_err() {
            bind.buffers = None;
            return;
        }
        versions[slot] = registry.get(id).unwrap().version;
    }
    let same_alloc = versions[0] == bind.versions[0];
    if !same_alloc
        || !bind
            .resident
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, &frame.rows))
    {
        let previous = bind
            .resident
            .as_ref()
            .filter(|_| same_alloc)
            .map_or(&[][..], |rows| rows.as_slice());
        if registry
            .write_changed(
                &queue,
                PIXEL_WORLD_SITE_INSTANCES_BUFFER,
                &frame.rows,
                frame.revision,
                previous,
            )
            .is_err()
        {
            bind.buffers = None;
            return;
        }
        bind.resident = Some(frame.rows.clone());
        bind.last_view = None;
    }
    if versions[3] != bind.versions[3] || bind.light_revision != Some(frame.light_revision) {
        if registry
            .write(&queue, SITE_LIGHTS, &frame.lights, frame.light_revision)
            .is_err()
        {
            bind.buffers = None;
            return;
        }
        bind.light_revision = Some(frame.light_revision);
    }
    if bind.versions != versions || bind.buffers.is_none() {
        bind.versions = versions;
        bind.last_view = None;
        bind.instances_bg = None;
        bind.buffers = Some(
            [
                PIXEL_WORLD_SITE_INSTANCES_BUFFER,
                SITE_VISIBLE_INDICES,
                SITE_DRAW_ARGS,
            ]
            .map(|id| registry.get(id).unwrap().buffer.clone()),
        );
    }
}

fn prepare_site_draw_bind_groups(
    pipelines: SitePipelines,
    registry: Res<GPUBufferRegistry>,
    mut bind: ResMut<SiteDrawBindGpu>,
    render_device: Res<RenderDevice>,
    pipeline_cache: Res<PipelineCache>,
    ready: Res<PixelWorldSiteGpuReady>,
) {
    let (Some(pipeline), Some(visibility)) = (pipelines.draw, pipelines.visibility) else {
        return;
    };
    if bind.buffers.is_some() && bind.instances_bg.is_none() {
        let layout = pipeline_cache.get_bind_group_layout(&pipeline.instances_layout);
        let entries = [
            PIXEL_WORLD_SITE_INSTANCES_BUFFER,
            SITE_VISIBLE_INDICES,
            SITE_LIGHTS,
        ]
        .into_iter()
        .enumerate()
        .map(|(binding, id)| BindGroupEntry {
            binding: binding as u32,
            resource: registry.get(id).unwrap().buffer.as_entire_binding(),
        })
        .collect::<Vec<_>>();
        bind.instances_bg = Some(render_device.create_bind_group(
            Some("pixel_world_site_instances_bg"),
            &layout,
            &entries,
        ));
    }
    ready.set(
        bind.buffers.is_some()
            && bind.instances_bg.is_some()
            // The world camera draws without multisampling, to either format.
            && pipeline.pipelines.iter().all(|by_samples| {
                matches!(pipeline_cache.get_render_pipeline_state(by_samples[0]), CachedPipelineState::Ok(_))
            })
            && visibility.ready(&pipeline_cache),
    );
}

fn pixel_world_site_draw_pass(
    view: ViewQuery<(
        &ExtractedView,
        &ViewTarget,
        &ViewDepthStencilTexture,
        &Msaa,
        Has<PixelWorldCamera>,
    )>,
    frame: Res<PixelWorldSiteGpuFrame>,
    pipelines: SitePipelines,
    cache: Res<PipelineCache>,
    mut bind: ResMut<SiteDrawBindGpu>,
    render_device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut ctx: RenderContext,
) {
    let (Some(pipeline_res), Some(visibility)) = (pipelines.draw, pipelines.visibility) else {
        return;
    };
    let (extracted_view, view_target, depth, msaa, host) = view.into_inner();
    if !host || !frame.active || frame.rows.is_empty() || !visibility.ready(&cache) {
        return;
    }
    let hdr = core2d_overlay_pipeline_hdr_index(extracted_view.target_format);
    let Some(pl) = cache.get_render_pipeline(pipeline_res.pipelines[hdr][msaa_index(msaa.samples())]) else {
        return;
    };
    let clip_from_world =
        extracted_view.clip_from_view * extracted_view.world_from_view.to_matrix().inverse();
    if bind.last_view != Some(clip_from_world) {
        let Some([instances, visible, args]) = &bind.buffers else {
            return;
        };
        visibility.encode(
            &render_device,
            &cache,
            ctx.command_encoder(),
            instances,
            visible,
            args,
            clip_from_world,
            frame.rows.len() as u32,
        );
        // Use a distinct uniform for each view. Queue writes to one shared uniform
        // would leave all passes using the final camera.
        let mut globals = UniformBuffer::from(SiteDrawGlobals {
            view_proj: clip_from_world,
        });
        globals.write_buffer(&render_device, &queue);
        let layout = cache.get_bind_group_layout(&pipeline_res.globals_layout);
        bind.globals_bg = Some(render_device.create_bind_group(
            Some("pixel_world_site_globals_bg"),
            &layout,
            &[
                BindGroupEntry {
                    binding: 0,
                    resource: globals.binding().unwrap(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: bind.daylight.binding().unwrap(),
                },
            ],
        ));
        bind.last_view = Some(clip_from_world);
    }
    let Some([_, _, args]) = &bind.buffers else {
        return;
    };
    let (Some(bg0), Some(bg1)) = (bind.globals_bg.as_ref(), bind.instances_bg.as_ref()) else {
        return;
    };

    let color = view_target.get_color_attachment();
    let depth_stencil = Some(depth.get_attachment(StoreOp::Store));
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("pixel_world_site_draw"),
        color_attachments: &[Some(color)],
        depth_stencil_attachment: depth_stencil,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_render_pipeline(pl);
    pass.set_bind_group(0, bg0, &[]);
    pass.set_bind_group(1, bg1, &[]);
    // One draw covers both templates. Quad instances collapse vertices past the first six.
    pass.draw_indirect(args, 0);
}

#[cfg(test)]
mod tests {
    #[test]
    fn site_shader_exports_template_draw() {
        let src = include_str!("../../../assets/shaders/cull/pixel_world_site.wgsl");
        assert!(src.contains("fn vs_main"));
        assert!(src.contains("fn fs_main"));
        assert!(src.contains("origin_kind"));
        for shader in [
            src,
            include_str!("../../../assets/shaders/cull/site_visibility.wgsl"),
        ] {
            let module = naga::front::wgsl::parse_str(shader)
                .unwrap_or_else(|e| panic!("{}", e.emit_to_string(shader)));
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::empty(),
            )
            .validate(&module)
            .expect("valid site shader");
        }
    }
}
