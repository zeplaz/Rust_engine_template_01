//! DX-5 — GPU heat shimmer: half-res screen heat mask (compute splat) + Core3d/Core2d post UV warp.
//!
//! Presentation only. Mask = packed [`FIRE_VISUAL_INSTANCES_BUFFER`] + blast cores from
//! [`crate::render::BlastDustBook`]. ES-4 reuses [`ScreenHeatMaskGpu`].
//! Soft depth uses focus-height + NDC fade (true depth-prepass parked — no PixelWorld depth RT).

use std::borrow::Cow;

use bevy::{
    asset::RenderAssetUsages,
    core_pipeline::{
        schedule::{Core2d, Core3d},
        Core2dSystems, Core3dSystems, FullscreenShader,
    },
    prelude::*,
    render::{
        extract_component::{
            ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin,
            UniformComponentPlugin,
        },
        extract_resource::{ExtractResource, ExtractResourcePlugin},
        render_asset::RenderAssets,
        render_resource::{
            binding_types::{sampler, texture_2d, uniform_buffer},
            *,
        },
        renderer::{
            RenderContext, RenderDevice, RenderGraph, RenderGraphSystems, RenderQueue, ViewQuery,
        },
        texture::GpuImage,
        view::ViewTarget,
        Render, RenderApp, RenderStartup, RenderSystems,
    },
};
use bytemuck::{Pod, Zeroable};

use crate::gui::tactical::map_camera::{MainWorldCamera, MainWorldCameraOrthoTrace};
use crate::gui::{SimulationMapTexture, WorldPresentationMode};
use crate::render::core::gpu_buffer_registry::{
    BufferId, BufferVisibility, GPUBufferRegistry, RegisteredBufferDescriptor,
    FIRE_VISUAL_INSTANCES_BUFFER,
};
use crate::render::extraction::RenderProjectionGraph;
use crate::render::fire_vfx::blast_dust::BlastDustBook;
use crate::render::pixel_world::{tile_to_world3, PixelWorldCamera, PixelWorldCameraFrame};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

const MASK_SHADER: &str = "shaders/post/heat_mask_splat.wgsl";
const SHIMMER_SHADER: &str = "shaders/post/heat_shimmer.wesl";
const WORKGROUP: u32 = 8;
const SPLAT_WG: u32 = 64;
const MAX_BLAST_CORES: usize = 48;
const MIN_PX_PER_TILE: f32 = 3.5;
const BLAST_CORES_BUFFER: BufferId = BufferId(9101);

/// Shared fire → screen heat mask (DX-5a). ES-4 reuses this handle.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
pub struct ScreenHeatMaskGpu {
    pub image: Handle<Image>,
    pub width: u32,
    pub height: u32,
}

impl Default for ScreenHeatMaskGpu {
    fn default() -> Self {
        Self {
            image: Handle::default(),
            width: 0,
            height: 0,
        }
    }
}

/// Operator / budget toggle (`HEAT_SHIMMER=0` forces off).
#[derive(Resource, Clone, Copy, Debug)]
pub struct HeatShimmerBudget {
    pub enabled: bool,
    pub intensity: f32,
}

impl Default for HeatShimmerBudget {
    fn default() -> Self {
        let enabled = std::env::var("HEAT_SHIMMER")
            .ok()
            .map(|v| !matches!(v.trim(), "0" | "false" | "off"))
            .unwrap_or(true);
        Self {
            enabled,
            intensity: 0.014,
        }
    }
}

#[derive(Resource, Clone, ExtractResource, ShaderType)]
#[extract_app(RenderApp)]
pub struct HeatMaskUniforms {
    pub view_proj_c0: Vec4,
    pub view_proj_c1: Vec4,
    pub view_proj_c2: Vec4,
    pub view_proj_c3: Vec4,
    pub eye: Vec4,
    pub mask_size: Vec2,
    pub time_secs: f32,
    pub fire_count: u32,
    pub blast_count: u32,
    pub enabled: u32,
    pub strength: f32,
    pub _pad: f32,
}

impl Default for HeatMaskUniforms {
    fn default() -> Self {
        Self {
            view_proj_c0: Vec4::X,
            view_proj_c1: Vec4::Y,
            view_proj_c2: Vec4::Z,
            view_proj_c3: Vec4::W,
            eye: Vec4::ZERO,
            mask_size: Vec2::ONE,
            time_secs: 0.0,
            fire_count: 0,
            blast_count: 0,
            enabled: 0,
            strength: 1.0,
            _pad: 0.0,
        }
    }
}

#[derive(Clone, Copy, Default, ShaderType, Pod, Zeroable)]
#[repr(C)]
struct GpuBlastCore {
    world_xyz_radius: Vec4,
    params: Vec4,
}

#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(RenderApp)]
struct HeatMaskBlastExtract {
    cores: Vec<GpuBlastCore>,
}

/// On [`PixelWorldCamera`]: drives the Core3d post pass.
#[derive(Component, Clone, Copy, ExtractComponent, ShaderType)]
#[extract_app(RenderApp)]
pub struct HeatShimmerSettings {
    pub intensity: f32,
    pub time_secs: f32,
    pub enabled: f32,
    pub _pad: f32,
}

impl Default for HeatShimmerSettings {
    fn default() -> Self {
        Self {
            intensity: 0.014,
            time_secs: 0.0,
            enabled: 0.0,
            _pad: 0.0,
        }
    }
}

pub struct HeatShimmerPlugin;

impl Plugin for HeatShimmerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ScreenHeatMaskGpu>()
            .init_resource::<HeatShimmerBudget>()
            .init_resource::<HeatMaskUniforms>()
            .init_resource::<HeatMaskBlastExtract>()
            .add_plugins((
                ExtractResourcePlugin::<ScreenHeatMaskGpu>::default(),
                ExtractResourcePlugin::<HeatMaskUniforms>::default(),
                ExtractResourcePlugin::<HeatMaskBlastExtract>::default(),
                ExtractComponentPlugin::<HeatShimmerSettings>::default(),
                UniformComponentPlugin::<HeatShimmerSettings>::default(),
            ))
            .add_systems(
                Update,
                (
                    ensure_screen_heat_mask_size,
                    publish_heat_mask_blast_extract,
                    sync_heat_mask_uniforms,
                    ensure_heat_shimmer_settings_on_cameras,
                    sync_heat_shimmer_settings_values,
                )
                    .chain()
                    .run_if(crate::gui::in_simulation_or_editor_map),
            );

        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<HeatMaskBindGpu>()
            .init_resource::<HeatMaskPassReady>()
            .add_systems(RenderStartup, (init_heat_mask_pipeline, init_heat_shimmer_pipeline))
            .add_systems(
                Render,
                (
                    prepare_blast_cores_buffer,
                    prepare_heat_mask_bind_groups.after(prepare_blast_cores_buffer),
                    prepare_heat_shimmer_bind_groups,
                )
                    .in_set(RenderSystems::PrepareBindGroups),
            )
            .add_systems(
                RenderGraph,
                heat_mask_pass
                    .in_set(RenderGraphSystems::Render)
                    .in_set(HeatMaskPassSet),
            )
            .add_systems(
                Core3d,
                heat_shimmer_post_system.in_set(Core3dSystems::PostProcess),
            )
            .add_systems(
                Core2d,
                heat_shimmer_post_system.in_set(Core2dSystems::EarlyPostProcess),
            )
            .configure_sets(
                RenderGraph,
                HeatMaskPassSet
                    .after(super::gpu_weather_fire_field::WeatherFireFieldPassSet)
                    .in_set(RenderGraphSystems::Render)
                    .before(bevy::core_pipeline::schedule::camera_driver),
            );
    }
}

#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
struct HeatMaskPassSet;

fn ensure_screen_heat_mask_size(
    tex: Option<Res<SimulationMapTexture>>,
    mut images: ResMut<Assets<Image>>,
    mut mask: ResMut<ScreenHeatMaskGpu>,
) {
    let Some(tex) = tex else {
        return;
    };
    let Some(rtt) = images.get(&tex.0) else {
        return;
    };
    let full_w = rtt.texture_descriptor.size.width.max(1);
    let full_h = rtt.texture_descriptor.size.height.max(1);
    let w = (full_w / 2).max(64);
    let h = (full_h / 2).max(64);
    if mask.image != Handle::default() && mask.width == w && mask.height == h {
        return;
    }
    let size = Extent3d {
        width: w,
        height: h,
        depth_or_array_layers: 1,
    };
    let mut image = Image {
        texture_descriptor: TextureDescriptor {
            label: Some("screen_heat_mask_dx5"),
            size,
            dimension: TextureDimension::D2,
            format: TextureFormat::R32Float,
            mip_level_count: 1,
            sample_count: 1,
            usage: TextureUsages::STORAGE_BINDING
                | TextureUsages::TEXTURE_BINDING
                | TextureUsages::COPY_DST,
            view_formats: &[],
        },
        ..default()
    };
    image.data = Some(vec![0u8; (w * h * 4) as usize]);
    image.asset_usage = RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD;
    mask.image = images.add(image);
    mask.width = w;
    mask.height = h;
}

fn view_proj_from_frame(frame: &PixelWorldCameraFrame) -> Mat4 {
    let fov_y = 2.0 * frame.tan_half_fov.atan();
    let proj = bevy::math::proj::perspective(fov_y, frame.aspect.max(0.05), 0.5, 8000.0);
    let rot = Mat4::from_quat(frame.rotation);
    let view = rot.transpose().mul_mat4(&Mat4::from_translation(-frame.eye));
    proj * view
}

/// Orthographic view-projection for the tactical Core2d map (tile XY → clip).
fn view_proj_from_ortho(ortho: &MainWorldCameraOrthoTrace) -> Mat4 {
    let hw = (ortho.fixed_width * 0.5).max(1.0);
    let hh = (ortho.fixed_height * 0.5).max(1.0);
    let c = ortho.camera_center;
    // Map plane is Z=0 looking −Z; splat shader uses world (x, y_height, −tile_y).
    let proj = bevy::math::proj::orthographic(-hw, hw, -hh, hh, -500.0, 500.0);
    let view = Mat4::from_translation(Vec3::new(-c.x, 0.0, c.y));
    proj * view
}

fn heat_shimmer_pixel_active(budget: &HeatShimmerBudget, frame: &PixelWorldCameraFrame) -> bool {
    budget.enabled && frame.active && frame.px_per_tile >= MIN_PX_PER_TILE
}

fn heat_shimmer_tactical_active(budget: &HeatShimmerBudget, ortho: &MainWorldCameraOrthoTrace) -> bool {
    budget.enabled
        && ortho.fixed_width > 1.0
        && ortho.fixed_height > 1.0
        && ortho.authority_zoom >= MIN_PX_PER_TILE
}

fn publish_heat_mask_blast_extract(
    time: Res<Time>,
    frame: Res<PixelWorldCameraFrame>,
    budget: Res<HeatShimmerBudget>,
    mode: Option<Res<WorldPresentationMode>>,
    ortho: Option<Res<MainWorldCameraOrthoTrace>>,
    dust: Option<Res<BlastDustBook>>,
    field: Option<Res<crate::render::pixel_world::PixelWorldTerrainField>>,
    mut out: ResMut<HeatMaskBlastExtract>,
) {
    out.cores.clear();
    let pixel = mode.is_some_and(|m| m.is_pixel_world());
    let tactical_on = ortho
        .as_ref()
        .is_some_and(|o| heat_shimmer_tactical_active(&budget, o));
    if !(pixel && heat_shimmer_pixel_active(&budget, &frame)) && !tactical_on {
        return;
    }
    let Some(dust) = dust else {
        return;
    };
    let now = time.elapsed_secs();
    for (centre, radius_tiles, strength) in dust.heat_cores(now) {
        if out.cores.len() >= MAX_BLAST_CORES {
            break;
        }
        let h = field
            .as_ref()
            .and_then(|f| f.surface_at(centre))
            .unwrap_or(frame.focus_height);
        let world = tile_to_world3(centre, h);
        let radius_m = radius_tiles * TILE_METRES_GAMEPLAY;
        out.cores.push(GpuBlastCore {
            world_xyz_radius: Vec4::new(world.x, world.y, world.z, radius_m.max(2.0)),
            params: Vec4::new(strength, 0.0, 0.0, 0.0),
        });
    }
}

fn sync_heat_mask_uniforms(
    time: Res<Time>,
    frame: Res<PixelWorldCameraFrame>,
    budget: Res<HeatShimmerBudget>,
    mode: Option<Res<WorldPresentationMode>>,
    ortho: Option<Res<MainWorldCameraOrthoTrace>>,
    mask: Res<ScreenHeatMaskGpu>,
    graph: Option<Res<RenderProjectionGraph>>,
    blast: Res<HeatMaskBlastExtract>,
    mut uniforms: ResMut<HeatMaskUniforms>,
) {
    let pixel = mode.is_some_and(|m| m.is_pixel_world());
    let pixel_on = pixel && heat_shimmer_pixel_active(&budget, &frame);
    let tactical_on = !pixel
        && ortho
            .as_ref()
            .is_some_and(|o| heat_shimmer_tactical_active(&budget, o));
    let enabled = (pixel_on || tactical_on) && mask.width > 0;
    let vp = if pixel_on {
        view_proj_from_frame(&frame)
    } else if let Some(o) = ortho.as_ref() {
        view_proj_from_ortho(o)
    } else {
        Mat4::IDENTITY
    };
    let cols = vp.to_cols_array_2d();
    uniforms.view_proj_c0 = Vec4::from_array(cols[0]);
    uniforms.view_proj_c1 = Vec4::from_array(cols[1]);
    uniforms.view_proj_c2 = Vec4::from_array(cols[2]);
    uniforms.view_proj_c3 = Vec4::from_array(cols[3]);
    uniforms.eye = if pixel_on {
        Vec4::new(frame.eye.x, frame.eye.y, frame.eye.z, frame.focus_height)
    } else {
        let c = ortho.map(|o| o.camera_center).unwrap_or(Vec2::ZERO);
        Vec4::new(c.x, 40.0, -c.y, 0.0)
    };
    uniforms.mask_size = Vec2::new(mask.width as f32, mask.height as f32);
    uniforms.time_secs = time.elapsed_secs();
    uniforms.fire_count = graph
        .as_ref()
        .map(|g| g.fire.instance_buffer.len() as u32)
        .unwrap_or(0);
    uniforms.blast_count = blast.cores.len() as u32;
    uniforms.enabled = u32::from(enabled);
    uniforms.strength = if tactical_on { 0.85 } else { 1.0 };
    uniforms._pad = 0.0;
}

fn ensure_heat_shimmer_settings_on_cameras(
    mut commands: Commands,
    bare_pixel: Query<Entity, (With<PixelWorldCamera>, Without<HeatShimmerSettings>)>,
    bare_tactical: Query<Entity, (With<MainWorldCamera>, Without<HeatShimmerSettings>)>,
) {
    for e in &bare_pixel {
        commands.entity(e).insert(HeatShimmerSettings::default());
    }
    for e in &bare_tactical {
        commands.entity(e).insert(HeatShimmerSettings::default());
    }
}

fn sync_heat_shimmer_settings_values(
    time: Res<Time>,
    budget: Res<HeatShimmerBudget>,
    frame: Res<PixelWorldCameraFrame>,
    mode: Option<Res<WorldPresentationMode>>,
    ortho: Option<Res<MainWorldCameraOrthoTrace>>,
    motion: Option<Res<crate::gui::ReducedMotionSettings>>,
    mut pixel_q: Query<&mut HeatShimmerSettings, With<PixelWorldCamera>>,
    mut tactical_q: Query<
        &mut HeatShimmerSettings,
        (With<MainWorldCamera>, Without<PixelWorldCamera>),
    >,
) {
    let pixel = mode.is_some_and(|m| m.is_pixel_world());
    let pixel_on = pixel && heat_shimmer_pixel_active(&budget, &frame);
    let tactical_on = !pixel
        && ortho
            .as_ref()
            .is_some_and(|o| heat_shimmer_tactical_active(&budget, o));
    // Reduced motion freezes the haze: the warp stays over the heat and does not move.
    let now = if crate::render::pixel_world::motion_still(motion.as_deref()) {
        0.0
    } else {
        time.elapsed_secs()
    };
    for mut s in &mut pixel_q {
        s.intensity = budget.intensity;
        s.time_secs = now;
        s.enabled = if pixel_on { 1.0 } else { 0.0 };
    }
    for mut s in &mut tactical_q {
        s.intensity = budget.intensity * 0.85;
        s.time_secs = now;
        s.enabled = if tactical_on { 1.0 } else { 0.0 };
    }
}

// --- Render world -----------------------------------------------------------

#[derive(Resource)]
struct HeatMaskPipeline {
    layout: BindGroupLayoutDescriptor,
    clear: CachedComputePipelineId,
    splat_fire: CachedComputePipelineId,
    splat_blast: CachedComputePipelineId,
}

#[derive(Resource, Default)]
struct HeatMaskBindGpu {
    bind_group: Option<BindGroup>,
}

#[derive(Resource, Default)]
struct HeatMaskPassReady {
    ready: bool,
}

#[derive(Component)]
struct HeatShimmerBindGroups {
    a: (TextureViewId, BindGroup),
    b: (TextureViewId, BindGroup),
}

#[derive(Resource)]
struct HeatShimmerPipeline {
    layout: BindGroupLayoutDescriptor,
    sampler: Sampler,
    heat_sampler: Sampler,
    /// `[LDR=0 / HDR=1][msaa 1,2,4,8]`. A post pass writes the resolved (single-sample) main
    /// texture, so every msaa column holds the same 1-sample PSO; only the format differs.
    pipelines: [[CachedRenderPipelineId; 4]; 2],
}

fn init_heat_mask_pipeline(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    pipeline_cache: Res<PipelineCache>,
) {
    let layout = BindGroupLayoutDescriptor {
        label: Cow::Borrowed("HeatMaskSplat"),
        entries: vec![
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::StorageTexture {
                    access: StorageTextureAccess::ReadWrite,
                    format: TextureFormat::R32Float,
                    view_dimension: TextureViewDimension::D2,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: Some(HeatMaskUniforms::min_size()),
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 2,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 3,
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
    let shader = asset_server.load(MASK_SHADER);
    let clear = pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
        layout: vec![layout.clone()],
        shader: shader.clone(),
        entry_point: Some(Cow::from("clear_mask")),
        ..default()
    });
    let splat_fire = pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
        layout: vec![layout.clone()],
        shader: shader.clone(),
        entry_point: Some(Cow::from("splat_fire")),
        ..default()
    });
    let splat_blast = pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
        layout: vec![layout.clone()],
        shader,
        entry_point: Some(Cow::from("splat_blast")),
        ..default()
    });
    commands.insert_resource(HeatMaskPipeline {
        layout,
        clear,
        splat_fire,
        splat_blast,
    });
}

fn init_heat_shimmer_pipeline(
    mut commands: Commands,
    render_device: Res<RenderDevice>,
    asset_server: Res<AssetServer>,
    fullscreen_shader: Res<FullscreenShader>,
    pipeline_cache: Res<PipelineCache>,
) {
    let layout = BindGroupLayoutDescriptor::new(
        "HeatShimmerPost",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
                uniform_buffer::<HeatShimmerSettings>(true),
            ),
        ),
    );
    let sampler = render_device.create_sampler(&SamplerDescriptor::default());
    let heat_sampler = render_device.create_sampler(&SamplerDescriptor {
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..default()
    });
    let shader = asset_server.load(SHIMMER_SHADER);
    let pipelines = std::array::from_fn(|hdr| {
        let format = if hdr == 0 {
            TextureFormat::Rgba8UnormSrgb
        } else {
            TextureFormat::Rgba16Float
        };
        let id = pipeline_cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some("heat_shimmer_post".into()),
            layout: vec![layout.clone()],
            vertex: fullscreen_shader.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: shader.clone(),
                entry_point: Some(Cow::from("fragment")),
                targets: vec![Some(ColorTargetState {
                    format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        });
        [id; 4]
    });
    commands.insert_resource(HeatShimmerPipeline {
        layout,
        sampler,
        heat_sampler,
        pipelines,
    });
}

fn prepare_blast_cores_buffer(
    extract: Res<HeatMaskBlastExtract>,
    mut registry: ResMut<GPUBufferRegistry>,
    render_device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let rows = if extract.cores.is_empty() {
        &[GpuBlastCore::default()][..]
    } else {
        extract.cores.as_slice()
    };
    let _ = registry.upload_pod_slice(
        &render_device,
        &queue,
        RegisteredBufferDescriptor {
            id: BLAST_CORES_BUFFER,
            size_bytes: (rows.len() * std::mem::size_of::<GpuBlastCore>()).max(16) as u64,
            usage: BufferUsages::COPY_DST | BufferUsages::STORAGE,
            visibility: BufferVisibility::RenderOnly,
            stride: std::mem::size_of::<GpuBlastCore>() as u32,
        },
        rows.len().max(1),
        rows,
        extract.cores.len() as u64,
    );
}

fn prepare_heat_mask_bind_groups(
    pipeline: Option<Res<HeatMaskPipeline>>,
    mask: Res<ScreenHeatMaskGpu>,
    uniforms: Res<HeatMaskUniforms>,
    gpu_images: Res<RenderAssets<GpuImage>>,
    registry: Res<GPUBufferRegistry>,
    mut bind: ResMut<HeatMaskBindGpu>,
    mut ready: ResMut<HeatMaskPassReady>,
    render_device: Res<RenderDevice>,
    pipeline_cache: Res<PipelineCache>,
    queue: Res<RenderQueue>,
) {
    let Some(pipeline) = pipeline else {
        return;
    };
    // Skip default / wrong-format handles — mismatched views panic wgpu (Rgba8 vs R32Float).
    if mask.image == Handle::default() || mask.width == 0 || mask.height == 0 {
        ready.ready = false;
        return;
    }
    let Some(gpu) = gpu_images.get(&mask.image) else {
        ready.ready = false;
        return;
    };
    if gpu.texture_descriptor.format != TextureFormat::R32Float {
        ready.ready = false;
        return;
    }
    let Some(fire_buf) = registry.get(FIRE_VISUAL_INSTANCES_BUFFER) else {
        ready.ready = false;
        return;
    };
    let Some(blast_buf) = registry.get(BLAST_CORES_BUFFER) else {
        ready.ready = false;
        return;
    };
    let mut ub = UniformBuffer::from((*uniforms).clone());
    ub.write_buffer(&render_device, &queue);
    let layout = pipeline_cache.get_bind_group_layout(&pipeline.layout);
    let Some(ub_binding) = ub.binding() else {
        ready.ready = false;
        return;
    };
    bind.bind_group = Some(render_device.create_bind_group(
        Some("heat_mask_splat_bg"),
        &layout,
        &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(&gpu.texture_view),
            },
            BindGroupEntry {
                binding: 1,
                resource: ub_binding,
            },
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: &fire_buf.buffer,
                    offset: 0,
                    size: None,
                }),
            },
            BindGroupEntry {
                binding: 3,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: &blast_buf.buffer,
                    offset: 0,
                    size: None,
                }),
            },
        ],
    ));
    ready.ready = true;
}

fn heat_mask_pass(
    pipeline: Option<Res<HeatMaskPipeline>>,
    bind: Res<HeatMaskBindGpu>,
    ready: Res<HeatMaskPassReady>,
    uniforms: Res<HeatMaskUniforms>,
    mask: Res<ScreenHeatMaskGpu>,
    pipeline_cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    if !ready.ready || uniforms.enabled == 0 {
        return;
    }
    let Some(pipeline) = pipeline else {
        return;
    };
    let Some(bg) = bind.bind_group.as_ref() else {
        return;
    };
    let Some(clear_p) = pipeline_cache.get_compute_pipeline(pipeline.clear) else {
        return;
    };
    let Some(fire_p) = pipeline_cache.get_compute_pipeline(pipeline.splat_fire) else {
        return;
    };
    let Some(blast_p) = pipeline_cache.get_compute_pipeline(pipeline.splat_blast) else {
        return;
    };
    let mut pass = ctx.command_encoder().begin_compute_pass(&ComputePassDescriptor {
        label: Some("heat_mask_splat"),
        ..default()
    });
    let gx = mask.width.div_ceil(WORKGROUP);
    let gy = mask.height.div_ceil(WORKGROUP);
    pass.set_bind_group(0, bg, &[]);
    pass.set_pipeline(clear_p);
    pass.dispatch_workgroups(gx, gy, 1);
    if uniforms.fire_count > 0 {
        pass.set_pipeline(fire_p);
        pass.dispatch_workgroups(uniforms.fire_count.div_ceil(SPLAT_WG), 1, 1);
    }
    if uniforms.blast_count > 0 {
        pass.set_pipeline(blast_p);
        pass.dispatch_workgroups(uniforms.blast_count.div_ceil(SPLAT_WG), 1, 1);
    }
}

fn prepare_heat_shimmer_bind_groups(
    mut commands: Commands,
    mut views: Query<
        (Entity, &ViewTarget, Option<&mut HeatShimmerBindGroups>),
        With<HeatShimmerSettings>,
    >,
    pipeline: Option<Res<HeatShimmerPipeline>>,
    mask: Res<ScreenHeatMaskGpu>,
    gpu_images: Res<RenderAssets<GpuImage>>,
    settings_uniforms: Res<ComponentUniforms<HeatShimmerSettings>>,
    pipeline_cache: Res<PipelineCache>,
    render_device: Res<RenderDevice>,
) {
    let Some(pipeline) = pipeline else {
        return;
    };
    let Some(settings_binding) = settings_uniforms.uniforms().binding() else {
        return;
    };
    let Some(heat_gpu) = gpu_images.get(&mask.image) else {
        return;
    };
    let layout = pipeline_cache.get_bind_group_layout(&pipeline.layout);
    let create = |texture: &TextureView| {
        (
            texture.id(),
            render_device.create_bind_group(
                Some("heat_shimmer_bg"),
                &layout,
                &BindGroupEntries::sequential((
                    texture,
                    &pipeline.sampler,
                    &heat_gpu.texture_view,
                    &pipeline.heat_sampler,
                    settings_binding.clone(),
                )),
            ),
        )
    };
    for (entity, view_target, mut maybe) in &mut views {
        let a = view_target.main_texture_view();
        let b = view_target.main_texture_other_view();
        if let Some(bg) = &mut maybe {
            if bg.a.0 != a.id() {
                bg.a = create(a);
            }
            if bg.b.0 != b.id() {
                bg.b = create(b);
            }
        } else {
            commands.entity(entity).insert(HeatShimmerBindGroups {
                a: create(a),
                b: create(b),
            });
        }
    }
}

fn heat_shimmer_post_system(
    view: ViewQuery<(
        &ViewTarget,
        &DynamicUniformIndex<HeatShimmerSettings>,
        &HeatShimmerBindGroups,
        &HeatShimmerSettings,
    )>,
    pipeline: Option<Res<HeatShimmerPipeline>>,
    pipeline_cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let Some(pipeline) = pipeline else {
        return;
    };
    let (view_target, settings_index, bind_groups, settings) = view.into_inner();
    if settings.enabled < 0.5 {
        return;
    }
    let hdr = usize::from(view_target.main_texture_format() != TextureFormat::Rgba8UnormSrgb);
    let Some(rp) = pipeline_cache.get_render_pipeline(pipeline.pipelines[hdr][0]) else {
        return;
    };
    let post = view_target.post_process_write();
    let (_, bind_group) = if bind_groups.a.0 == post.source.id() {
        &bind_groups.a
    } else {
        &bind_groups.b
    };
    let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
        label: Some("heat_shimmer_post"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: post.destination,
            depth_slice: None,
            resolve_target: None,
            ops: Operations::default(),
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(rp);
    pass.set_bind_group(0, bind_group, &[settings_index.index()]);
    pass.draw(0..3, 0..1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_defaults_on() {
        // Env may be set in CI; just ensure construction is total.
        let _ = HeatShimmerBudget::default();
        assert_eq!(std::mem::size_of::<GpuBlastCore>(), 32);
    }

    #[test]
    fn reduced_motion_freezes_the_shimmer_clock() {
        let clock = |enabled: bool| {
            let mut world = World::new();
            world.init_resource::<Time>();
            world.resource_mut::<Time>().advance_by(std::time::Duration::from_secs(3));
            world.init_resource::<HeatShimmerBudget>();
            world.init_resource::<PixelWorldCameraFrame>();
            world.insert_resource(crate::gui::ReducedMotionSettings { enabled });
            let cam = world.spawn((MainWorldCamera, HeatShimmerSettings::default())).id();
            let sync = world.register_system(sync_heat_shimmer_settings_values);
            world.run_system(sync).unwrap();
            world.get::<HeatShimmerSettings>(cam).unwrap().time_secs
        };
        assert_eq!(clock(false), 3.0);
        assert_eq!(clock(true), 0.0);
    }
}
