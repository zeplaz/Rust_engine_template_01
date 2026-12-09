//! Phase F — registry-backed world fire particle instancing (compute pass + metrics).

use std::borrow::Cow;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::storage::GpuShaderBuffer;
use bevy::render::{
    render_resource::{
        binding_types::uniform_buffer,
        *,
    },
    renderer::{RenderContext, RenderDevice, RenderGraph, RenderGraphSystems, RenderQueue},
    Render, RenderApp, RenderStartup, RenderSystems,
};

use crate::gui::{GPU_FIRE_INSTANCE_BUDGET_CEILING, RepresentationResult};
#[cfg(test)]
use crate::render::pipelines::gpu_instanced_quad::{FireSparkDrawExtension, ParticleSystemUniforms};
use crate::render::fx_spine::fire_smoke_shader_handles::FIRE_PARTICLE_WGSL;
use crate::render::core::gpu_bind_group_registry::{
    BindGroupBufferBinding, GPUBindGroupRegistry, WORLD_FIRE_PARTICLE_DRAW_BIND_GROUP,
    WORLD_FIRE_PARTICLE_EXPANDED_BIND_GROUP, WORLD_FIRE_PARTICLE_SPARK_BIND_GROUP,
};
use crate::render::core::gpu_buffer_registry::{
    FIRE_PARTICLE_CULLED_INSTANCES_BUFFER, FIRE_PARTICLE_EXPANDED_VERTICES_BUFFER,
    FIRE_PARTICLE_INDIRECT_DISPATCH_BUFFER, FIRE_PARTICLE_INSTANCES_BUFFER,
    FIRE_SPARK_STATE_BUFFER, GPUBufferRegistry, RegisteredBufferDescriptor, BufferVisibility,
};
use crate::render::fire_vfx::{fire_spark_compute_enabled, GpuParticleQuadVertex, WorldFireParticleGpuStorage};
use crate::render::core::gpu_packed_formats::{fire_particle_expanded_vertex_format, packed_byte_size};
use crate::render::pipelines::gpu_spark_compute::{FireSparkComputePrepareSet, SparkSimState};
use crate::render::core::gpu_representation_metrics::GpuRepresentationMetrics;

/// Shared with [`crate::render::pipelines::gpu_indirect_draw::GPU_INDIRECT_DISPATCH_WORKGROUP`] (MIG-A10).
pub const PARTICLE_WORKGROUP: u32 = 64;

#[derive(Resource, Clone, ShaderType)]
pub struct WorldFireParticleDrawUniforms {
    pub instance_count: u32,
    pub max_instances: u32,
    pub time_secs: f32,
    pub camera_zoom: f32,
    pub zoom_alpha: f32,
    pub spark_sim_enabled: f32,
}

/// Matches `DenseHeatVfxMeta` in `fire_particle.wgsl` (group 4).
#[derive(Resource, Clone, Copy, ShaderType)]
pub struct DenseHeatVfxMetaGpu {
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: u32,
    pub height: u32,
    pub chunk_spacing: f32,
    pub enabled: f32,
    pub _pad0: f32,
    pub _pad1: f32,
}

impl Default for DenseHeatVfxMetaGpu {
    fn default() -> Self {
        Self {
            origin_x: 0,
            origin_y: 0,
            width: 0,
            height: 0,
            chunk_spacing: crate::render::extraction::fire_view_extract::FIRE_VIEW_CHUNK_SPACING_WORLD,
            enabled: 0.0,
            _pad0: 0.0,
            _pad1: 0.0,
        }
    }
}

#[cfg(test)]
impl WorldFireParticleDrawUniforms {
    #[must_use]
    pub fn particle_system(&self) -> ParticleSystemUniforms {
        ParticleSystemUniforms {
            instance_count: self.instance_count,
            max_instances: self.max_instances,
            time_secs: self.time_secs,
            camera_zoom: self.camera_zoom,
            zoom_alpha: self.zoom_alpha,
        }
    }

    #[must_use]
    pub fn fire_extension(&self) -> FireSparkDrawExtension {
        FireSparkDrawExtension {
            spark_sim_enabled: self.spark_sim_enabled,
        }
    }
}

impl Default for WorldFireParticleDrawUniforms {
    fn default() -> Self {
        Self {
            instance_count: 0,
            max_instances: 0,
            time_secs: 0.0,
            camera_zoom: 1.0,
            zoom_alpha: 0.5,
            spark_sim_enabled: 0.0,
        }
    }
}

#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct WorldFireParticleDrawDispatch {
    pub instance_count: u32,
    pub dispatch_count: u32,
}

#[derive(Resource)]
pub struct WorldFireParticleDrawUniformGpu {
    pub uniform: UniformBuffer<WorldFireParticleDrawUniforms>,
    pub bind_group: Option<BindGroup>,
}

impl Default for WorldFireParticleDrawUniformGpu {
    fn default() -> Self {
        Self {
            uniform: UniformBuffer::from(WorldFireParticleDrawUniforms::default()),
            bind_group: None,
        }
    }
}

#[derive(Resource, Clone)]
pub struct InstancedParticleExpandPipeline {
    pub expand_shader: Handle<Shader>,
    pub entry_point: Cow<'static, str>,
}

/// Fire lane registers the expand compute shader path.
#[derive(Resource, Clone, Default)]
pub struct FireParticlePipelineConfig;

#[derive(Resource)]
struct WorldFireParticleDrawPipeline {
    layout: BindGroupLayoutDescriptor,
    instance_layout: BindGroupLayoutDescriptor,
    expanded_layout: BindGroupLayoutDescriptor,
    spark_layout: BindGroupLayoutDescriptor,
    dense_layout: BindGroupLayoutDescriptor,
    pipeline: CachedComputePipelineId,
}

#[derive(Resource)]
struct DenseHeatVfxUniformGpu {
    uniform: UniformBuffer<DenseHeatVfxMetaGpu>,
}

impl Default for DenseHeatVfxUniformGpu {
    fn default() -> Self {
        Self {
            uniform: UniformBuffer::from(DenseHeatVfxMetaGpu::default()),
        }
    }
}

#[derive(Resource, Default)]
struct WorldFireParticleDenseBindGroup {
    bind_group: Option<BindGroup>,
}

#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
pub struct WorldFireParticleDrawPassSet;

#[derive(Resource, Default)]
struct WorldFireParticleDrawPassReady {
    ready: bool,
}

pub fn register_world_fire_particle_draw(app: &mut App) {
    app.init_resource::<WorldFireParticleDrawDispatch>();
    crate::render::pipelines::gpu_spark_compute::register_fire_spark_compute(app);
    super::gpu_fire_particle_raster::register_fire_particle_raster_draw(app);

    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };

    render_app
        .init_resource::<GpuRepresentationMetrics>()
        .init_resource::<WorldFireParticleDrawUniforms>()
        .init_resource::<WorldFireParticleDrawUniformGpu>()
        .init_resource::<DenseHeatVfxUniformGpu>()
        .init_resource::<WorldFireParticleDenseBindGroup>()
        .init_resource::<WorldFireParticleDrawDispatch>()
        .init_resource::<WorldFireParticleDrawPassReady>()
        .add_systems(RenderStartup, init_world_fire_particle_draw_pipeline)
        .add_systems(
            Render,
            (
                prepare_world_fire_particle_draw_uniforms.after(FireSparkComputePrepareSet),
                // After frustum cull prepare so CULLED buffer exists for expand bind.
                prepare_world_fire_particle_draw_bind_group
                    .after(prepare_world_fire_particle_draw_uniforms)
                    .after(crate::render::pipelines::gpu_frustum_cull::FireFrustumCullPrepareSet),
                record_world_fire_particle_draw_dispatch
                    .after(prepare_world_fire_particle_draw_bind_group),
            )
                .chain()
                .in_set(RenderSystems::PrepareBindGroups),
        )
        .add_systems(
            RenderGraph,
            (
                ensure_world_fire_particle_draw_pipeline_ready,
                world_fire_particle_draw_pass.after(ensure_world_fire_particle_draw_pipeline_ready),
            )
                .chain()
                .in_set(RenderGraphSystems::Render)
                .in_set(WorldFireParticleDrawPassSet),
        );
}

fn init_world_fire_particle_draw_pipeline(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    pipeline_cache: Res<PipelineCache>,
) {
    let layout = BindGroupLayoutDescriptor::new(
        "WorldFireParticleDrawUniforms",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (uniform_buffer::<WorldFireParticleDrawUniforms>(false),),
        ),
    );
    let instance_layout = BindGroupLayoutDescriptor {
        label: Cow::Borrowed("WorldFireParticleInstances"),
        entries: vec![BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    };
    let expanded_layout = BindGroupLayoutDescriptor {
        label: Cow::Borrowed("WorldFireParticleExpandedVertices"),
        entries: vec![BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Storage { read_only: false },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    };
    let spark_layout = BindGroupLayoutDescriptor {
        label: Cow::Borrowed("WorldFireParticleSparkState"),
        entries: vec![BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    };
    let dense_layout = BindGroupLayoutDescriptor {
        label: Cow::Borrowed("WorldFireParticleDenseHeat"),
        entries: vec![
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: Some(DenseHeatVfxMetaGpu::min_size()),
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    };
    let shader = asset_server.load(FIRE_PARTICLE_WGSL);
    commands.insert_resource(InstancedParticleExpandPipeline {
        expand_shader: shader.clone(),
        entry_point: Cow::Borrowed("expand_instances"),
    });
    commands.insert_resource(FireParticlePipelineConfig);
    let pipeline = pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
        layout: vec![
            layout.clone(),
            instance_layout.clone(),
            expanded_layout.clone(),
            spark_layout.clone(),
            dense_layout.clone(),
        ],
        shader,
        entry_point: Some(Cow::from("expand_instances")),
        ..default()
    });
    commands.insert_resource(WorldFireParticleDrawPipeline {
        layout,
        instance_layout,
        expanded_layout,
        spark_layout,
        dense_layout,
        pipeline,
    });
}

fn prepare_world_fire_particle_draw_uniforms(
    storage: Option<Res<WorldFireParticleGpuStorage>>,
    extracted: Option<Res<crate::render::fire_vfx::WorldFireParticleFrame>>,
    cam: Option<Res<crate::render::ExtractedCameraMetrics>>,
    mut uniforms: ResMut<WorldFireParticleDrawUniforms>,
) {
    let count = storage.as_ref().map(|s| s.instance_count).unwrap_or(0);
    let max_instances = extracted
        .as_ref()
        .map(|f| {
            f.gpu_capacity
                .min(GPU_FIRE_INSTANCE_BUDGET_CEILING)
                .min(u32::MAX as usize) as u32
        })
        .unwrap_or(0);
    uniforms.instance_count = count;
    uniforms.max_instances = max_instances;
    uniforms.time_secs = extracted
        .as_ref()
        .map(|f| f.anim_time_secs)
        .unwrap_or(0.0);
    if let Some(c) = cam.as_deref() {
        uniforms.camera_zoom = c.zoom_level;
        uniforms.zoom_alpha = c.zoom_alpha;
    }
    uniforms.spark_sim_enabled = if fire_spark_compute_enabled() { 1.0 } else { 0.0 };
}

/// Buffer / bind-group registries for the particle draw prepare path.
#[derive(SystemParam)]
struct FireParticleDrawRegistries<'w> {
    registry: ResMut<'w, GPUBufferRegistry>,
    bind_registry: ResMut<'w, GPUBindGroupRegistry>,
    metrics: ResMut<'w, GpuRepresentationMetrics>,
}

/// Uniform / dense-heat GPU writers for particle draw.
#[derive(SystemParam)]
struct FireParticleDrawUniformState<'w> {
    uniform_gpu: ResMut<'w, WorldFireParticleDrawUniformGpu>,
    dense_uniform: ResMut<'w, DenseHeatVfxUniformGpu>,
    dense_bg: ResMut<'w, WorldFireParticleDenseBindGroup>,
    uniforms: Res<'w, WorldFireParticleDrawUniforms>,
}

/// Render device / queue / pipeline cache for bind-group builds.
#[derive(SystemParam)]
struct FireParticleDrawGpuDevice<'w> {
    pipeline: Res<'w, WorldFireParticleDrawPipeline>,
    render_device: Res<'w, RenderDevice>,
    pipeline_cache: Res<'w, PipelineCache>,
    queue: Res<'w, RenderQueue>,
    gpu_shader_buffers: Res<'w, RenderAssets<GpuShaderBuffer>>,
}

/// Optional dense-heat + particle storage inputs.
#[derive(SystemParam)]
struct FireParticleDrawStorageInputs<'w> {
    storage: Option<Res<'w, WorldFireParticleGpuStorage>>,
    dense_handles: Option<Res<'w, crate::compute::DenseHeatGpuHandles>>,
    dense_job: Option<Res<'w, crate::compute::DenseHeatGpuJob>>,
}

fn prepare_world_fire_particle_draw_bind_group(
    device: FireParticleDrawGpuDevice,
    registries: FireParticleDrawRegistries,
    uniform_state: FireParticleDrawUniformState,
    storage_inputs: FireParticleDrawStorageInputs,
) {
    let FireParticleDrawGpuDevice {
        pipeline,
        render_device,
        pipeline_cache,
        queue,
        gpu_shader_buffers,
    } = device;
    let FireParticleDrawRegistries {
        mut registry,
        mut bind_registry,
        mut metrics,
    } = registries;
    let FireParticleDrawUniformState {
        mut uniform_gpu,
        mut dense_uniform,
        mut dense_bg,
        uniforms,
    } = uniform_state;
    let FireParticleDrawStorageInputs {
        storage,
        dense_handles,
        dense_job,
    } = storage_inputs;

    let Some(storage) = storage else {
        return;
    };
    if storage.instance_count == 0 {
        bind_registry.invalidate(WORLD_FIRE_PARTICLE_DRAW_BIND_GROUP);
        bind_registry.invalidate(WORLD_FIRE_PARTICLE_EXPANDED_BIND_GROUP);
        bind_registry.invalidate(WORLD_FIRE_PARTICLE_SPARK_BIND_GROUP);
        return;
    }

    // Prefer GPU-culled rows when the cull pass has allocated them; else source upload.
    let buffer_id = if registry.get(FIRE_PARTICLE_CULLED_INSTANCES_BUFFER).is_some() {
        FIRE_PARTICLE_CULLED_INSTANCES_BUFFER
    } else {
        FIRE_PARTICLE_INSTANCES_BUFFER
    };
    let Some(instance_buf) = registry.get(buffer_id) else {
        return;
    };
    if !bind_registry.is_valid(WORLD_FIRE_PARTICLE_DRAW_BIND_GROUP, &registry) {
        let instance_layout = pipeline_cache.get_bind_group_layout(&pipeline.instance_layout);
        let instance_bg = render_device.create_bind_group(
            None,
            &instance_layout,
            &[BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: &instance_buf.buffer,
                    offset: 0,
                    size: None,
                }),
            }],
        );
        bind_registry.insert(
            WORLD_FIRE_PARTICLE_DRAW_BIND_GROUP,
            instance_bg,
            vec![BindGroupBufferBinding {
                buffer_id,
                buffer_version: instance_buf.version,
            }],
        );
    }

    let expanded_format = fire_particle_expanded_vertex_format();
    const HARD: usize = GPU_FIRE_INSTANCE_BUDGET_CEILING;
    let max_expand_u = (uniforms.max_instances as usize).min(HARD);
    let max_expand_instances = max_expand_u as u32;
    if max_expand_instances > 0 {
        // One instance expands to a quad (4 vertices); keep a minimum scratch row count for
        // alignment without treating `max_instances == 0` as `1` row (that would lie to the GPU).
        let expanded_rows = max_expand_u.saturating_mul(4).max(4);
        let expanded_needed = packed_byte_size(expanded_format, expanded_rows);
        #[cfg(debug_assertions)]
        {
            let worst_rows = HARD.saturating_mul(4).max(4);
            let worst_needed = packed_byte_size(expanded_format, worst_rows);
            debug_assert!(
                expanded_needed <= worst_needed,
                "expanded particle scratch exceeds HARD ceiling (expanded_needed={expanded_needed}, worst={worst_needed})"
            );
        }
        metrics.record_gpu_alloc_request(expanded_needed);
        let expanded_id = FIRE_PARTICLE_EXPANDED_VERTICES_BUFFER;
        // Allocate once. A per-frame empty upload writes a zero vertex and fights the
        // expand compute for the same position buffer (raster then draws the wipe).
        let already_allocated = registry
            .get(expanded_id)
            .is_some_and(|b| b.size_bytes >= expanded_needed);
        if !already_allocated {
            let _ = registry.upload_pod_slice(
                &render_device,
                &queue,
                RegisteredBufferDescriptor {
                    id: expanded_format.buffer_id,
                    size_bytes: expanded_needed,
                    usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                    visibility: BufferVisibility::RenderOnly,
                    stride: expanded_format.stride,
                },
                expanded_rows,
                &[] as &[GpuParticleQuadVertex],
                max_expand_instances as u64,
            );
        }
        let Some(expanded_buf) = registry.get(expanded_id) else {
            return;
        };
        if !bind_registry.is_valid(WORLD_FIRE_PARTICLE_EXPANDED_BIND_GROUP, &registry) {
            let expanded_layout = pipeline_cache.get_bind_group_layout(&pipeline.expanded_layout);
            let expanded_bg = render_device.create_bind_group(
                None,
                &expanded_layout,
                &[BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: &expanded_buf.buffer,
                        offset: 0,
                        size: None,
                    }),
                }],
            );
            bind_registry.insert(
                WORLD_FIRE_PARTICLE_EXPANDED_BIND_GROUP,
                expanded_bg,
                vec![BindGroupBufferBinding {
                    buffer_id: expanded_id,
                    buffer_version: expanded_buf.version,
                }],
            );
        }
    } else {
        bind_registry.invalidate(WORLD_FIRE_PARTICLE_EXPANDED_BIND_GROUP);
    }

    if let Some(spark_buf) = registry.get(FIRE_SPARK_STATE_BUFFER) {
        if !bind_registry.is_valid(WORLD_FIRE_PARTICLE_SPARK_BIND_GROUP, &registry) {
            let spark_layout = pipeline_cache.get_bind_group_layout(&pipeline.spark_layout);
            let spark_bg = render_device.create_bind_group(
                None,
                &spark_layout,
                &[BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: &spark_buf.buffer,
                        offset: 0,
                        size: None,
                    }),
                }],
            );
            bind_registry.insert(
                WORLD_FIRE_PARTICLE_SPARK_BIND_GROUP,
                spark_bg,
                vec![BindGroupBufferBinding {
                    buffer_id: FIRE_SPARK_STATE_BUFFER,
                    buffer_version: spark_buf.version,
                }],
            );
        }
    } else if storage.instance_count > 0 {
        // Expand compute requires binding 3 even when spark-sim is off — upload identity rows.
        let rows = storage.instance_count as usize;
        let spark_rows: Vec<SparkSimState> = (0..rows.max(1))
            .map(|_| SparkSimState::default())
            .collect();
        let stride = std::mem::size_of::<SparkSimState>() as u32;
        let _ = registry.upload_pod_slice(
            &render_device,
            &queue,
            RegisteredBufferDescriptor {
                id: FIRE_SPARK_STATE_BUFFER,
                size_bytes: (spark_rows.len() * stride as usize) as u64,
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                visibility: BufferVisibility::RenderAndCompute,
                stride,
            },
            spark_rows.len(),
            &spark_rows,
            1,
        );
        if let Some(spark_buf) = registry.get(FIRE_SPARK_STATE_BUFFER) {
            let spark_layout = pipeline_cache.get_bind_group_layout(&pipeline.spark_layout);
            let spark_bg = render_device.create_bind_group(
                None,
                &spark_layout,
                &[BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: &spark_buf.buffer,
                        offset: 0,
                        size: None,
                    }),
                }],
            );
            bind_registry.insert(
                WORLD_FIRE_PARTICLE_SPARK_BIND_GROUP,
                spark_bg,
                vec![BindGroupBufferBinding {
                    buffer_id: FIRE_SPARK_STATE_BUFFER,
                    buffer_version: spark_buf.version,
                }],
            );
        }
    }

    uniform_gpu.uniform.set((*uniforms).clone());
    uniform_gpu.uniform.write_buffer(&render_device, &queue);
    if uniform_gpu.bind_group.is_none() {
        let uniform_layout = pipeline_cache.get_bind_group_layout(&pipeline.layout);
        uniform_gpu.bind_group = Some(render_device.create_bind_group(
            None,
            &uniform_layout,
            &BindGroupEntries::single(&uniform_gpu.uniform),
        ));
    }

    // CQ-50 residual: bind dense heat GPU lattice for expand reinforce (group 4).
    prepare_dense_heat_vfx_bind_group(
        &pipeline,
        &mut dense_uniform,
        &mut dense_bg,
        &render_device,
        &queue,
        &pipeline_cache,
        &gpu_shader_buffers,
        dense_handles.as_deref(),
        dense_job.as_deref(),
    );
}

fn prepare_dense_heat_vfx_bind_group(
    pipeline: &WorldFireParticleDrawPipeline,
    dense_uniform: &mut DenseHeatVfxUniformGpu,
    dense_bg: &mut WorldFireParticleDenseBindGroup,
    render_device: &RenderDevice,
    queue: &RenderQueue,
    pipeline_cache: &PipelineCache,
    gpu_shader_buffers: &RenderAssets<GpuShaderBuffer>,
    dense_handles: Option<&crate::compute::DenseHeatGpuHandles>,
    dense_job: Option<&crate::compute::DenseHeatGpuJob>,
) {
    let meta = match (dense_handles, dense_job) {
        (Some(_), Some(job)) if job.active && job.width > 0 && job.height > 0 => DenseHeatVfxMetaGpu {
            origin_x: job.origin.x,
            origin_y: job.origin.y,
            width: job.width,
            height: job.height,
            chunk_spacing: crate::render::extraction::fire_view_extract::FIRE_VIEW_CHUNK_SPACING_WORLD,
            enabled: 1.0,
            _pad0: 0.0,
            _pad1: 0.0,
        },
        _ => DenseHeatVfxMetaGpu::default(),
    };
    dense_uniform.uniform.set(meta);
    dense_uniform.uniform.write_buffer(render_device, queue);
    let Some(params_binding) = dense_uniform.uniform.binding() else {
        dense_bg.bind_group = None;
        return;
    };
    let Some(handles) = dense_handles else {
        dense_bg.bind_group = None;
        return;
    };
    let Some(gpu_a) = gpu_shader_buffers.get(&handles.field_a) else {
        dense_bg.bind_group = None;
        return;
    };
    let dense_layout = pipeline_cache.get_bind_group_layout(&pipeline.dense_layout);
    dense_bg.bind_group = Some(render_device.create_bind_group(
        Some("world_fire_dense_heat_vfx"),
        &dense_layout,
        &BindGroupEntries::sequential((
            params_binding,
            gpu_a.buffer.as_entire_buffer_binding(),
        )),
    ));
}

fn record_world_fire_particle_draw_dispatch(
    storage: Option<Res<WorldFireParticleGpuStorage>>,
    extracted: Option<Res<crate::render::fire_vfx::WorldFireParticleFrame>>,
    mut draw: ResMut<WorldFireParticleDrawDispatch>,
    mut metrics: ResMut<GpuRepresentationMetrics>,
) {
    let count = storage.as_ref().map(|s| s.instance_count).unwrap_or(0);
    let capped = extracted
        .as_ref()
        .map(|f| {
            if f.gpu_capacity == 0 {
                0
            } else {
                count
            }
        })
        .unwrap_or(count);
    draw.instance_count = capped;
    draw.dispatch_count = if capped > 0 {
        capped.div_ceil(PARTICLE_WORKGROUP)
    } else {
        0
    };
    metrics.record_draw_instances(capped);
    metrics.record_dispatch_count(draw.dispatch_count);
}

fn ensure_world_fire_particle_draw_pipeline_ready(
    pipeline: Option<Res<WorldFireParticleDrawPipeline>>,
    cache: Res<PipelineCache>,
    mut ready: ResMut<WorldFireParticleDrawPassReady>,
) {
    if ready.ready {
        return;
    }
    let Some(pipeline) = pipeline else {
        return;
    };
    if matches!(
        cache.get_compute_pipeline_state(pipeline.pipeline),
        CachedPipelineState::Ok(_)
    ) {
        ready.ready = true;
    }
}

fn world_fire_particle_draw_pass(
    world: &World,
    mut ctx: RenderContext,
    ready: Res<WorldFireParticleDrawPassReady>,
) {
    if !ready.ready {
        return;
    }
    let draw = world.resource::<WorldFireParticleDrawDispatch>();
    if draw.dispatch_count == 0 {
        return;
    }
    let Some(uniform_gpu) = world.get_resource::<WorldFireParticleDrawUniformGpu>() else {
        return;
    };
    let Some(uniform_bg) = uniform_gpu.bind_group.as_ref() else {
        return;
    };
    let bind_registry = world.resource::<GPUBindGroupRegistry>();
    let Some(instance_entry) = bind_registry.get(WORLD_FIRE_PARTICLE_DRAW_BIND_GROUP) else {
        return;
    };
    let Some(expanded_entry) = bind_registry.get(WORLD_FIRE_PARTICLE_EXPANDED_BIND_GROUP) else {
        return;
    };
    let Some(spark_entry) = bind_registry.get(WORLD_FIRE_PARTICLE_SPARK_BIND_GROUP) else {
        return;
    };
    let Some(dense_entry) = world
        .get_resource::<WorldFireParticleDenseBindGroup>()
        .and_then(|d| d.bind_group.as_ref())
    else {
        return;
    };
    let pipeline = world.resource::<WorldFireParticleDrawPipeline>();
    let cache = world.resource::<PipelineCache>();
    let pl = cache
        .get_compute_pipeline(pipeline.pipeline)
        .expect("world fire particle draw pipeline must be ready");
    let mut pass = ctx
        .command_encoder()
        .begin_compute_pass(&ComputePassDescriptor::default());
    pass.set_pipeline(pl);
    pass.set_bind_group(0, uniform_bg, &[]);
    pass.set_bind_group(1, &instance_entry.bind_group, &[]);
    pass.set_bind_group(2, &expanded_entry.bind_group, &[]);
    pass.set_bind_group(3, &spark_entry.bind_group, &[]);
    pass.set_bind_group(4, dense_entry, &[]);
    // RND-12: prefer GPU-written DispatchIndirectArgs (frustum cull finalize).
    let registry = world.resource::<GPUBufferRegistry>();
    if let Some(indirect) = registry.get(FIRE_PARTICLE_INDIRECT_DISPATCH_BUFFER) {
        pass.dispatch_workgroups_indirect(&indirect.buffer, 0);
    } else {
        pass.dispatch_workgroups(draw.dispatch_count, 1, 1);
    }
}

pub fn sync_particle_draw_dispatch_from_policy(
    policy: Res<RepresentationResult>,
    particles: Res<crate::render::fire_vfx::WorldFireParticleFrame>,
    mut draw: ResMut<WorldFireParticleDrawDispatch>,
    mut metrics: ResMut<GpuRepresentationMetrics>,
) {
    if policy.gpu_budget.particle_rows_cap == 0 || !policy.particle_policy.instanced_draw {
        draw.dispatch_count = 0;
        draw.instance_count = 0;
        metrics.record_draw_instances(0);
        metrics.record_dispatch_count(0);
        return;
    }
    let capacity = if particles.gpu_capacity == 0 {
        0
    } else {
        particles
            .gpu_capacity
            .min(GPU_FIRE_INSTANCE_BUDGET_CEILING)
            .min(u32::MAX as usize) as u32
    };
    let capped = particles
        .instances
        .len()
        .min(policy.gpu_budget.particle_rows_cap)
        .min(capacity as usize) as u32;
    draw.instance_count = capped;
    draw.dispatch_count = if capped > 0 {
        capped.div_ceil(PARTICLE_WORKGROUP)
    } else {
        0
    };
    metrics.record_draw_instances(capped);
    metrics.record_dispatch_count(draw.dispatch_count);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::{GpuBudgetPolicy, RepresentationBand, RepresentationResult};
    use crate::render::core::gpu_bind_group_registry::BindGroupId;
    use crate::render::core::gpu_buffer_registry::BufferId;

    #[test]
    fn policy_sync_aligns_draw_dispatch_with_particles() {
        let mut app = App::new();
        app.init_resource::<WorldFireParticleDrawDispatch>();
        app.init_resource::<GpuRepresentationMetrics>();
        app.init_resource::<crate::render::fire_vfx::WorldFireParticleFrame>();
        let mut particles = crate::render::fire_vfx::WorldFireParticleFrame::default();
        particles.instances.resize(8, Default::default());
        app.insert_resource(particles);
        let mut policy = RepresentationResult::default();
        policy.gpu_budget.particle_rows_cap = 3;
        policy.particle_policy.instanced_draw = true;
        app.insert_resource(policy);
        app.add_systems(Update, sync_particle_draw_dispatch_from_policy);
        app.update();
        let draw = app.world().resource::<WorldFireParticleDrawDispatch>();
        assert_eq!(draw.instance_count, 3);
        assert_eq!(draw.dispatch_count, 1);
    }

    #[test]
    fn zero_instances_zero_dispatch() {
        let mut app = App::new();
        app.init_resource::<WorldFireParticleDrawDispatch>();
        app.init_resource::<GpuRepresentationMetrics>();
        app.init_resource::<crate::render::fire_vfx::WorldFireParticleFrame>();
        app.insert_resource(RepresentationResult {
            active_band: RepresentationBand::Strategic,
            gpu_budget: GpuBudgetPolicy {
                particle_rows_cap: 0,
                fire_instance_cap: 0,
                reserved_capacity: 0,
                active_capacity: 0,
            },
            ..Default::default()
        });
        app.add_systems(Update, sync_particle_draw_dispatch_from_policy);
        app.update();
        let draw = app.world().resource::<WorldFireParticleDrawDispatch>();
        assert_eq!(draw.dispatch_count, 0);
        assert_eq!(draw.instance_count, 0);
    }

    #[test]
    fn draw_dispatch_scales_with_instance_count() {
        let mut draw = WorldFireParticleDrawDispatch::default();
        draw.instance_count = 130;
        draw.dispatch_count = draw.instance_count.div_ceil(PARTICLE_WORKGROUP);
        assert_eq!(draw.dispatch_count, 3);
    }

    #[test]
    fn spark_sim_uniform_follows_compute_env_gate() {
        let enabled = fire_spark_compute_enabled();
        let mut uniforms = WorldFireParticleDrawUniforms::default();
        uniforms.spark_sim_enabled = if enabled { 1.0 } else { 0.0 };
        if enabled {
            assert_eq!(uniforms.spark_sim_enabled, 1.0);
        } else {
            assert_eq!(uniforms.spark_sim_enabled, 0.0);
        }
    }

    #[test]
    fn draw_uniforms_split_into_system_and_fire_extension() {
        let u = WorldFireParticleDrawUniforms {
            instance_count: 4,
            max_instances: 64,
            time_secs: 1.5,
            camera_zoom: 0.8,
            zoom_alpha: 0.72,
            spark_sim_enabled: 1.0,
        };
        let sys = u.particle_system();
        assert_eq!(sys.instance_count, 4);
        assert_eq!(sys.zoom_alpha, 0.72);
        assert_eq!(u.fire_extension().spark_sim_enabled, 1.0);
    }

    #[test]
    fn particle_draw_bind_group_id_is_stable() {
        assert_eq!(WORLD_FIRE_PARTICLE_DRAW_BIND_GROUP, BindGroupId(2));
        assert_eq!(WORLD_FIRE_PARTICLE_EXPANDED_BIND_GROUP, BindGroupId(3));
        assert_eq!(FIRE_PARTICLE_INSTANCES_BUFFER, BufferId(3));
        assert_eq!(FIRE_PARTICLE_EXPANDED_VERTICES_BUFFER, BufferId(6));
        assert_eq!(FIRE_PARTICLE_INDIRECT_DISPATCH_BUFFER, BufferId(17));
    }
}
