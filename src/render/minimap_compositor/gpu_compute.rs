//! GPU compute dispatch for minimap compositor (render world).

use std::borrow::Cow;

use bevy::prelude::*;
use bevy::render::extract_resource::ExtractResourcePlugin;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    binding_types::{texture_2d, texture_storage_2d, uniform_buffer},
    *,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderGraph, RenderGraphSystems, RenderQueue};
use bevy::render::texture::{FallbackImage, GpuImage};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::ShaderCacheError;

use super::composite::{
    MinimapCompositeDispatch, MinimapCompositeHeatTextures, MinimapCompositeParamsGpu,
    MINIMAP_COMPOSITE_SHADER,
};
use super::state::minimap_gpu_compositor_env_enabled;
use super::diagnostics::{MINIMAP_GPU_DEDUP_SKIP_COUNT, MINIMAP_GPU_EXECUTE_COUNT};

const WORKGROUP: u32 = 8;
const STORAGE_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

#[derive(Resource, Clone, Copy, ShaderType, Default)]
pub struct MinimapCompositeUniforms {
    pub fire_heat_enabled: u32,
    pub logistics_heat_enabled: u32,
    pub construction_heat_enabled: u32,
    pub ecology_heat_enabled: u32,
    pub fow_heat_enabled: u32,
    pub ew_heat_enabled: u32,
    pub overlay_revision: u32,
    pub logistics_rows: u32,
    pub construction_rows: u32,
    pub ecology_rows: u32,
    pub fow_rows: u32,
    pub ew_rows: u32,
    pub terrain_from_bake: u32,
    pub water_enabled: u32,
}

impl From<MinimapCompositeParamsGpu> for MinimapCompositeUniforms {
    fn from(p: MinimapCompositeParamsGpu) -> Self {
        Self {
            fire_heat_enabled: p.fire_heat_enabled,
            logistics_heat_enabled: p.logistics_heat_enabled,
            construction_heat_enabled: p.construction_heat_enabled,
            ecology_heat_enabled: p.ecology_heat_enabled,
            fow_heat_enabled: p.fow_heat_enabled,
            ew_heat_enabled: p.ew_heat_enabled,
            overlay_revision: p.overlay_revision as u32,
            logistics_rows: p.logistics_rows,
            construction_rows: p.construction_rows,
            ecology_rows: p.ecology_rows,
            fow_rows: p.fow_rows,
            ew_rows: p.ew_rows,
            terrain_from_bake: p.terrain_from_bake,
            water_enabled: p.water_enabled,
        }
    }
}

#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
struct MinimapCompositePassSet;

#[derive(Resource)]
struct MinimapCompositePipeline {
    layout: BindGroupLayoutDescriptor,
    pipeline: CachedComputePipelineId,
}

#[derive(Resource, Default)]
struct MinimapCompositeBindGpu {
    bind_group: Option<BindGroup>,
    /// Commit the bind group was built for. Rebuilt on every commit: the CPU-written storage
    /// textures are re-uploaded (new GPU texture, same asset id) and the bake can change.
    commit_stamp: u64,
}

#[derive(Resource, Default)]
struct MinimapCompositePassReady {
    pipeline_ready: bool,
    last_executed_commit_stamp: u64,
}

pub fn register_minimap_composite_gpu(app: &mut App) {
    if !minimap_gpu_compositor_env_enabled() {
        return;
    }

    app.add_plugins((
        ExtractResourcePlugin::<MinimapCompositeDispatch>::default(),
        ExtractResourcePlugin::<MinimapCompositeHeatTextures>::default(),
        ExtractResourcePlugin::<super::water::MinimapWaterTexture>::default(),
    ));

    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_resource::<MinimapCompositeBindGpu>()
        .init_resource::<MinimapCompositePassReady>()
        .add_systems(RenderStartup, init_minimap_composite_pipeline)
        .add_systems(
            Render,
            prepare_minimap_composite_bind_groups.in_set(RenderSystems::PrepareBindGroups),
        )
        .add_systems(
            RenderGraph,
            minimap_composite_pass
                .in_set(RenderGraphSystems::Render)
                .in_set(MinimapCompositePassSet)
                .before(bevy::core_pipeline::schedule::camera_driver),
        );
}

fn init_minimap_composite_pipeline(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    pipeline_cache: Res<PipelineCache>,
) {
    let layout = BindGroupLayoutDescriptor::new(
        "MinimapComposite",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                texture_storage_2d(STORAGE_FORMAT, StorageTextureAccess::ReadOnly),
                texture_storage_2d(STORAGE_FORMAT, StorageTextureAccess::ReadOnly),
                texture_storage_2d(STORAGE_FORMAT, StorageTextureAccess::ReadOnly),
                texture_storage_2d(STORAGE_FORMAT, StorageTextureAccess::ReadOnly),
                texture_storage_2d(STORAGE_FORMAT, StorageTextureAccess::ReadOnly),
                texture_storage_2d(STORAGE_FORMAT, StorageTextureAccess::ReadOnly),
                texture_storage_2d(STORAGE_FORMAT, StorageTextureAccess::ReadOnly),
                texture_storage_2d(STORAGE_FORMAT, StorageTextureAccess::WriteOnly),
                uniform_buffer::<MinimapCompositeUniforms>(false),
                texture_2d(TextureSampleType::Float { filterable: true }),
                texture_2d(TextureSampleType::Float { filterable: true }),
            ),
        ),
    );

    let shader = asset_server.load(MINIMAP_COMPOSITE_SHADER);
    let pipeline = pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
        layout: vec![layout.clone()],
        shader,
        entry_point: Some(Cow::from("composite")),
        ..default()
    });

    commands.insert_resource(MinimapCompositePipeline { layout, pipeline });
}

fn prepare_minimap_composite_bind_groups(
    pipeline: Res<MinimapCompositePipeline>,
    gpu_images: Res<RenderAssets<GpuImage>>,
    dispatch: Res<MinimapCompositeDispatch>,
    heat: Res<MinimapCompositeHeatTextures>,
    mut bind_gpu: ResMut<MinimapCompositeBindGpu>,
    fallback: Res<FallbackImage>,
    water: Option<Res<super::water::MinimapWaterTexture>>,
    render_device: Res<RenderDevice>,
    pipeline_cache: Res<PipelineCache>,
    queue: Res<RenderQueue>,
) {
    if !dispatch.has_commit() || bind_gpu.commit_stamp == dispatch.commit_stamp {
        return;
    }

    let Some(terrain) = gpu_images.get(&heat.terrain) else {
        return;
    };
    let Some(fire) = gpu_images.get(&heat.fire) else {
        return;
    };
    let Some(logistics) = gpu_images.get(&heat.logistics) else {
        return;
    };
    let Some(construction) = gpu_images.get(&heat.construction) else {
        return;
    };
    let Some(ecology) = gpu_images.get(&heat.ecology) else {
        return;
    };
    let Some(fow) = gpu_images.get(&heat.fow) else {
        return;
    };
    let Some(ew) = gpu_images.get(&heat.ew) else {
        return;
    };
    let Some(output) = gpu_images.get(&dispatch.output) else {
        return;
    };

    // Land from the GPU world bake when the main world says so and it is uploaded; else the
    // terrain storage texture (CPU raster copy) with a fallback image in the bake slot.
    let bake = (dispatch.params.terrain_from_bake != 0)
        .then(|| gpu_images.get(&dispatch.terrain))
        .flatten();
    let bake_view = bake.map_or(&fallback.d2.texture_view, |b| &b.texture_view);
    let water_gpu = water.as_deref().and_then(|w| gpu_images.get(&w.image));
    let water_view = water_gpu.map_or(&fallback.d2.texture_view, |w| &w.texture_view);
    let mut ub_value: MinimapCompositeUniforms = dispatch.params.into();
    ub_value.terrain_from_bake = u32::from(bake.is_some());
    ub_value.water_enabled = u32::from(dispatch.params.water_enabled != 0 && water_gpu.is_some());
    let mut ub = UniformBuffer::from(ub_value);
    ub.write_buffer(&render_device, &queue);

    let layout = pipeline_cache.get_bind_group_layout(&pipeline.layout);
    let bind_group = render_device.create_bind_group(
        None,
        &layout,
        &BindGroupEntries::sequential((
            &terrain.texture_view,
            &fire.texture_view,
            &logistics.texture_view,
            &construction.texture_view,
            &ecology.texture_view,
            &fow.texture_view,
            &ew.texture_view,
            &output.texture_view,
            &ub,
            bake_view,
            water_view,
        )),
    );

    bind_gpu.bind_group = Some(bind_group);
    bind_gpu.commit_stamp = dispatch.commit_stamp;
}

fn minimap_composite_pass(
    mut ctx: RenderContext,
    pipeline: Option<Res<MinimapCompositePipeline>>,
    cache: Res<PipelineCache>,
    mut ready: ResMut<MinimapCompositePassReady>,
    dispatch: Res<MinimapCompositeDispatch>,
    bind_gpu: Res<MinimapCompositeBindGpu>,
    heat: Res<MinimapCompositeHeatTextures>,
    gpu_images: Res<RenderAssets<GpuImage>>,
) {
    if !ready.pipeline_ready {
        if let Some(pipeline) = pipeline.as_ref() {
            match cache.get_compute_pipeline_state(pipeline.pipeline) {
                CachedPipelineState::Ok(_) => ready.pipeline_ready = true,
                CachedPipelineState::Err(ShaderCacheError::ShaderNotLoaded(_)) => {}
                CachedPipelineState::Err(e) => {
                    super::diagnostics::MINIMAP_GPU_SHADER_FAILED
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                    bevy::log::error!(
                        target: "minimap_compositor",
                        "GPU minimap shader failed — falling back to CPU raster. \
                         Fix assets/{MINIMAP_COMPOSITE_SHADER}: {e}"
                    );
                }
                _ => {}
            }
        }
        if !ready.pipeline_ready {
            return;
        }
    }

    if !dispatch.has_commit() {
        return;
    }

    if dispatch.commit_stamp == ready.last_executed_commit_stamp {
        MINIMAP_GPU_DEDUP_SKIP_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        return;
    }

    let Some(bind_group) = bind_gpu.bind_group.as_ref() else {
        return;
    };

    let Some(pipeline) = pipeline.as_ref() else {
        return;
    };
    let Some(pl) = cache.get_compute_pipeline(pipeline.pipeline) else {
        return;
    };

    let Some(terrain_gpu) = gpu_images.get(&heat.terrain) else {
        return;
    };

    let w = terrain_gpu.texture_descriptor.size.width;
    let h = terrain_gpu.texture_descriptor.size.height;
    if w == 0 || h == 0 {
        return;
    }

    let dx = w.div_ceil(WORKGROUP);
    let dy = h.div_ceil(WORKGROUP);

    let mut pass = ctx
        .command_encoder()
        .begin_compute_pass(&ComputePassDescriptor::default());
    pass.set_pipeline(pl);
    pass.set_bind_group(0, bind_group, &[]);
    pass.dispatch_workgroups(dx, dy, 1);
    ready.last_executed_commit_stamp = dispatch.commit_stamp;
    MINIMAP_GPU_EXECUTE_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}
