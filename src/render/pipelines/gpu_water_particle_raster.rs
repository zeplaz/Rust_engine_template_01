//! Raster pass for world water particles (D-W05/D-W10 — fire spine clone).

use bevy::asset::AssetServer;
use bevy::core_pipeline::Core2d;
use bevy::prelude::*;

use bevy::render::render_resource::ShaderType;
use bevy::render::{
    camera::ExtractedCamera,
    extract_resource::ExtractResource,
    render_resource::{CachedRenderPipelineId, PipelineCache},
    renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery},
    view::{ExtractedView, Msaa, ViewDepthStencilTexture, ViewTarget},
    Render, RenderApp, RenderStartup, RenderSystems,
};

use crate::gui::{RepresentationResult, TileDebugRenderHost};
use crate::render::pipelines::core2d_overlay_order::{core2d_overlay_pipeline_hdr_index, Core2dOverlaySet};
use crate::render::pipelines::particle_raster::{
    begin_particle_pass, msaa_index, particle_pipeline_descriptor, particle_view_proj,
    ParticleRasterBindings, ParticleRasterLayouts, ParticleRasterSpec,
};
use crate::render::core::gpu_buffer_registry::{GPUBufferRegistry, WATER_PARTICLE_EXPANDED_VERTICES_BUFFER};
use crate::render::pipelines::gpu_water_particles::WorldWaterParticleFrame;
use crate::render::ExtractedCameraMetrics;

pub const WATER_PARTICLE_DRAW_WGSL: &str = "shaders/water/water_particle_draw.wgsl";

const RASTER: ParticleRasterSpec = ParticleRasterSpec {
    label: "water_particle_raster",
    globals_layout: "water_particle_globals_layout",
    expanded_layout: "water_particle_expanded_layout",
    globals_bind_group: "water_particle_globals_bind_group",
    expanded_bind_group: "water_particle_expanded_bind_group",
    depth_bias_constant: -2,
    depth_bias_slope: -0.5,
};

#[derive(Resource, Clone, Copy, Default, ExtractResource, ShaderType)]
#[extract_app(RenderApp)]
pub struct WaterParticleDrawGlobals {
    pub view_proj: Mat4,
    pub vertex_count: u32,
    pub time_secs: f32,
    pub zoom_alpha: f32,
    pub _pad: f32,
}

#[derive(Resource)]
struct WaterParticleRasterPipeline {
    layouts: ParticleRasterLayouts,
    pipelines: [[CachedRenderPipelineId; 4]; 2],
}

#[derive(Resource, Default)]
struct WaterParticleRasterBindGpu(ParticleRasterBindings<WaterParticleDrawGlobals>);

pub fn register_world_water_particle_raster(app: &mut App) {
    app.init_resource::<WaterParticleDrawGlobals>()
        .add_plugins(bevy::render::extract_resource::ExtractResourcePlugin::<
            WaterParticleDrawGlobals,
        >::default())
        .add_systems(
            Update,
            sync_water_particle_draw_globals
                .after(crate::render::pipelines::gpu_water_particles::emit_world_water_particles_from_catalog)
                .after(crate::render::ExtractedCameraMetricsSet::Sync)
                .run_if(crate::gui::in_simulation_or_editor_map),
        )
        .add_systems(
            PostUpdate,
            sync_water_particle_draw_globals
                .after(crate::render::ExtractedCameraMetricsSet::Sync)
                .run_if(crate::gui::in_simulation_or_editor_map),
        );

    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };

    render_app
        .init_resource::<WaterParticleRasterBindGpu>()
        .add_systems(RenderStartup, init_water_particle_raster_pipeline)
        .add_systems(
            Render,
            prepare_water_particle_raster_bind_groups.in_set(RenderSystems::PrepareBindGroups),
        )
        .add_systems(
            Core2d,
            water_particle_raster_pass.in_set(Core2dOverlaySet::WaterParticleRaster),
        );
}

fn sync_water_particle_draw_globals(
    policy: Res<RepresentationResult>,
    particles: Res<WorldWaterParticleFrame>,
    metrics: Res<ExtractedCameraMetrics>,
    mut globals: ResMut<WaterParticleDrawGlobals>,
) {
    *globals = WaterParticleDrawGlobals::default();
    globals.time_secs = particles.anim_time_secs;
    if !policy.particle_policy.instanced_draw {
        return;
    }
    let cap = particles.instances.len();
    if cap == 0 {
        return;
    }
    let Some(view_proj) = particle_view_proj(&metrics) else {
        return;
    };
    globals.view_proj = view_proj;
    globals.vertex_count = (cap as u32).saturating_mul(6);
    globals.time_secs = particles.anim_time_secs;
    globals.zoom_alpha = metrics.zoom_alpha;
}

fn init_water_particle_raster_pipeline(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    pipeline_cache: Res<PipelineCache>,
) {
    let layouts = ParticleRasterLayouts::new::<WaterParticleDrawGlobals>(&RASTER);
    let shader = asset_server.load(WATER_PARTICLE_DRAW_WGSL);
    let pipelines = std::array::from_fn(|hdr| {
        std::array::from_fn(|msaa| {
            pipeline_cache.queue_render_pipeline(particle_pipeline_descriptor(&RASTER, &layouts, &shader, hdr, msaa))
        })
    });
    commands.insert_resource(WaterParticleRasterPipeline { layouts, pipelines });
}

fn prepare_water_particle_raster_bind_groups(
    globals: Res<WaterParticleDrawGlobals>,
    pipeline: Res<WaterParticleRasterPipeline>,
    registry: Res<GPUBufferRegistry>,
    mut bind_gpu: ResMut<WaterParticleRasterBindGpu>,
    render_device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    pipeline_cache: Res<PipelineCache>,
) {
    let vertices = (globals.vertex_count > 0)
        .then(|| registry.get(WATER_PARTICLE_EXPANDED_VERTICES_BUFFER))
        .flatten();
    bind_gpu.0.write_globals(&RASTER, *globals, &pipeline.layouts, &render_device, &queue, &pipeline_cache);
    bind_gpu.0.bind_vertices(&RASTER, vertices, &pipeline.layouts, &render_device, &pipeline_cache);
}

fn water_particle_raster_pass(
    world: &World,
    view: ViewQuery<(
        &ExtractedCamera,
        &ExtractedView,
        &ViewTarget,
        &ViewDepthStencilTexture,
        &Msaa,
        Has<TileDebugRenderHost>,
    )>,
    mut ctx: RenderContext,
) {
    let (_camera, extracted_view, view_target, depth, msaa, host) = view.into_inner();
    if !host {
        return;
    }
    let globals = world.resource::<WaterParticleDrawGlobals>();
    if globals.vertex_count == 0 {
        return;
    }
    let Some(bind_groups) = world.resource::<WaterParticleRasterBindGpu>().0.ready() else {
        return;
    };

    let pipeline_res = world.resource::<WaterParticleRasterPipeline>();
    let cache = world.resource::<PipelineCache>();
    let hdr = core2d_overlay_pipeline_hdr_index(extracted_view.target_format);
    let si = msaa_index(msaa.samples());
    let pipeline_id = pipeline_res.pipelines[hdr][si];
    let Some(pl) = cache.get_render_pipeline(pipeline_id) else {
        return;
    };

    let mut pass = begin_particle_pass(&mut ctx, &RASTER, view_target, depth, pl, bind_groups);
    pass.draw(0..globals.vertex_count, 0..1);
}
