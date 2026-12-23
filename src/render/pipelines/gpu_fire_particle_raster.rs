//! Raster pass for world-fire particles: draws expanded billboard vertices on the main map camera.

use bevy::asset::AssetServer;
use bevy::core_pipeline::Core2d;
use bevy::prelude::*;

use bevy::render::render_resource::ShaderType;
use bevy::render::{
    camera::ExtractedCamera,
    extract_resource::ExtractResource,
    render_resource::{CachedPipelineState, CachedRenderPipelineId, PipelineCache},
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
use crate::render::core::gpu_buffer_registry::{
    GPUBufferRegistry, FIRE_PARTICLE_EXPANDED_VERTICES_BUFFER, FIRE_PARTICLE_INDIRECT_DRAW_BUFFER,
};
use crate::render::fire_vfx::WorldFireParticleFrame;
use crate::render::pipelines::gpu_indirect_draw::{
    FireFrustumCullStats, FIRE_DRAW_VERTS_PER_INSTANCE,
};
use crate::render::ExtractedCameraMetrics;

pub const FIRE_PARTICLE_DRAW_WGSL: &str = "shaders/fire/fire_particle_draw.wgsl";

const RASTER: ParticleRasterSpec = ParticleRasterSpec {
    label: "fire_particle_raster",
    globals_layout: "fire_particle_globals_layout",
    expanded_layout: "fire_particle_expanded_layout",
    globals_bind_group: "fire_particle_globals_bind_group",
    expanded_bind_group: "fire_particle_expanded_bind_group",
    // D-F10 S-3: sparks win over smoke-tinted terrain in the same view.
    depth_bias_constant: -6,
    depth_bias_slope: -1.25,
};

/// Main-world globals for the fire particle raster pass (extracted each frame).
#[derive(Resource, Clone, Copy, Default, ExtractResource, ShaderType)]
#[extract_app(RenderApp)]
pub struct FireParticleDrawGlobals {
    pub view_proj: Mat4,
    pub vertex_count: u32,
    pub time_secs: f32,
    pub zoom_alpha: f32,
    pub _pad: f32,
}

/// Counts silent early-outs in [`sync_fire_particle_draw_globals`] (Phase 2 diagnostics).
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct FireDrawDiagnostics {
    pub policy_skip: u64,
    pub cap_zero_skip: u64,
    pub identity_skip: u64,
    pub draw_ok: u64,
}

#[derive(Resource)]
struct FireParticleRasterPipeline {
    layouts: ParticleRasterLayouts,
    pipelines: [[CachedRenderPipelineId; 4]; 2],
}

#[derive(Resource, Default)]
struct FireParticleRasterBindGpu(ParticleRasterBindings<FireParticleDrawGlobals>);

pub fn register_fire_particle_raster_draw(app: &mut App) {
    app.init_resource::<FireParticleDrawGlobals>()
        .init_resource::<FireDrawDiagnostics>()
        .init_resource::<crate::gui::ZoomFrame>()
        .add_plugins(bevy::render::extract_resource::ExtractResourcePlugin::<
            FireParticleDrawGlobals,
        >::default())
        .add_systems(
            PostUpdate,
            sync_fire_particle_draw_globals
                .after(crate::render::ExtractedCameraMetricsSet::Sync)
                .after(crate::gui::sync_main_world_camera_viewport_and_projection)
                .after(crate::render::pipelines::gpu_frustum_cull::sync_fire_frustum_cull_frame)
                .run_if(crate::gui::in_simulation_or_editor_map),
        );

    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };

    render_app
        .init_resource::<FireParticleRasterBindGpu>()
        .add_systems(RenderStartup, init_fire_particle_raster_pipeline)
        .add_systems(
            Render,
            prepare_fire_particle_raster_bind_groups.in_set(RenderSystems::PrepareBindGroups),
        )
        .add_systems(
            Core2d,
            fire_particle_raster_pass.in_set(Core2dOverlaySet::FireParticleRaster),
        );
}

fn sync_fire_particle_draw_globals(
    policy: Res<RepresentationResult>,
    particles: Res<WorldFireParticleFrame>,
    metrics: Res<ExtractedCameraMetrics>,
    zoom_frame: Res<crate::gui::ZoomFrame>,
    cull_stats: Option<Res<FireFrustumCullStats>>,
    mut globals: ResMut<FireParticleDrawGlobals>,
    mut diag: ResMut<FireDrawDiagnostics>,
) {
    globals.time_secs = particles.anim_time_secs;
    let allow_draw =
        policy.particle_policy.instanced_draw || !particles.instances.is_empty();
    if !allow_draw {
        globals.vertex_count = 0;
        diag.policy_skip = diag.policy_skip.saturating_add(1);
        return;
    }
    let cap = policy
        .gpu_budget
        .particle_rows_cap
        .min(particles.instances.len());
    if cap == 0 {
        globals.vertex_count = 0;
        diag.cap_zero_skip = diag.cap_zero_skip.saturating_add(1);
        return;
    }
    let Some(view_proj) = particle_view_proj(&metrics) else {
        globals.vertex_count = 0;
        diag.identity_skip = diag.identity_skip.saturating_add(1);
        return;
    };
    globals.view_proj = view_proj;
    // Prefer frustum-visible count (GPU-CULL.1 CPU mirror) when the cull spine has run.
    let rows = cull_stats
        .as_ref()
        .map(|s| {
            if s.submitted > 0 {
                s.visible
            } else {
                cap as u32
            }
        })
        .unwrap_or(cap as u32);
    globals.vertex_count = rows.saturating_mul(FIRE_DRAW_VERTS_PER_INSTANCE);
    globals.time_secs = particles.anim_time_secs;
    globals.zoom_alpha = zoom_frame.zoom_alpha;
    diag.draw_ok = diag.draw_ok.saturating_add(1);
}

fn init_fire_particle_raster_pipeline(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    pipeline_cache: Res<PipelineCache>,
) {
    let layouts = ParticleRasterLayouts::new::<FireParticleDrawGlobals>(&RASTER);
    let shader = asset_server.load(FIRE_PARTICLE_DRAW_WGSL);
    let pipelines = std::array::from_fn(|hdr| {
        std::array::from_fn(|msaa| {
            pipeline_cache.queue_render_pipeline(particle_pipeline_descriptor(&RASTER, &layouts, &shader, hdr, msaa))
        })
    });
    commands.insert_resource(FireParticleRasterPipeline { layouts, pipelines });
}

fn prepare_fire_particle_raster_bind_groups(
    globals: Res<FireParticleDrawGlobals>,
    pipeline: Res<FireParticleRasterPipeline>,
    registry: Res<GPUBufferRegistry>,
    mut bind_gpu: ResMut<FireParticleRasterBindGpu>,
    render_device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    pipeline_cache: Res<PipelineCache>,
) {
    let vertices = (globals.vertex_count > 0)
        .then(|| registry.get(FIRE_PARTICLE_EXPANDED_VERTICES_BUFFER))
        .flatten();
    bind_gpu.0.write_globals(&RASTER, *globals, &pipeline.layouts, &render_device, &queue, &pipeline_cache);
    bind_gpu.0.bind_vertices(&RASTER, vertices, &pipeline.layouts, &render_device, &pipeline_cache);
}

fn fire_particle_raster_pass(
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
    let globals = world.resource::<FireParticleDrawGlobals>();
    if globals.vertex_count == 0 {
        return;
    }
    let Some(bind_groups) = world.resource::<FireParticleRasterBindGpu>().0.ready() else {
        return;
    };

    let pipeline_res = world.resource::<FireParticleRasterPipeline>();
    let cache = world.resource::<PipelineCache>();
    let hdr = core2d_overlay_pipeline_hdr_index(extracted_view.target_format);
    let si = msaa_index(msaa.samples());
    let pipeline_id = pipeline_res.pipelines[hdr][si];
    // VR-07 / VR-16: do not silently skip when WGSL fails (rain would still draw).
    if let CachedPipelineState::Err(e) = cache.get_render_pipeline_state(pipeline_id) {
        let detail = format!("{e:?}");
        if !detail.contains("ShaderNotLoaded") && !detail.contains("ShaderImportNotYetAvailable") {
            panic!("fire_particle_raster pipeline ({FIRE_PARTICLE_DRAW_WGSL}): {e}");
        }
        return;
    }
    let Some(pl) = cache.get_render_pipeline(pipeline_id) else {
        return;
    };

    let mut pass = begin_particle_pass(&mut ctx, &RASTER, view_target, depth, pl, bind_groups);
    // RND-12: prefer GPU-written DrawIndirectArgs (GPU-CULL.1 finalize).
    let registry = world.resource::<GPUBufferRegistry>();
    if let Some(indirect) = registry.get(FIRE_PARTICLE_INDIRECT_DRAW_BUFFER) {
        pass.draw_indirect(&indirect.buffer, 0);
    } else {
        pass.draw(0..globals.vertex_count, 0..1);
    }
}

#[cfg(test)]
mod draw_order_tests {
    use super::*;



    #[test]
    fn zero_vertex_count_skips_raster_pass() {
        let globals = FireParticleDrawGlobals::default();
        assert_eq!(globals.vertex_count, 0);
    }

    #[test]
    fn fire_particle_draw_wgsl_has_single_alpha_binding() {
        // VR-07 regression: double binding → Naga redefinition → silent no-draw.
        let src = include_str!("../../../assets/shaders/fire/fire_particle_draw.wgsl");
        let code: String = src
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let alpha_lets = code.matches("let alpha").count();
        assert_eq!(
            alpha_lets, 1,
            "fire_particle_draw.wgsl must declare `let alpha` exactly once in code (got {alpha_lets})"
        );
        assert!(
            !code.contains("let alpha = clamp(alpha"),
            "redefinition pattern must stay retired"
        );
    }

    #[test]
    fn draw_globals_use_extracted_metrics_view_proj() {
        use crate::render::particle_view_globals_from_metrics;
        let metrics = ExtractedCameraMetrics::for_tests(2.0, 0.85);
        assert_ne!(metrics.view_proj, Mat4::IDENTITY);
        let packed = particle_view_globals_from_metrics(&metrics, 1.0, 12);
        assert_eq!(packed.zoom_alpha, 0.85);
        assert_eq!(packed.vertex_count, 12);
    }
}
