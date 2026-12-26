//! PixelWorld3D water — GPU field Material (PLAN-FINAL-GPU-PRESENTATION-v1).
//!
//! **GPU-D:** static XZ grid (rebuild only on ROI size/origin change). The vertex shader lifts
//! each vertex from the DF-3 field + a companion bed texture; the fragment shader owns the look.
//! [`plan_gpu_stubs_kill_v1.md`](../../dev/plan_gpu_stubs_kill_v1.md) Upgrade D.
//!
//! **Sheet rule (WV-1)** — one vertex per field-texel corner, so every texel is exactly one quad
//! over its voxel column(s):
//! - a quad draws only where its own texel is wet (nearest texel, not a bilinear blend), so the
//!   shoreline is the wet tiles' edge, the same edge the voxel columns have;
//! - a corner sits at the highest surface of the wet texels that touch it ([`corner_surface`]).
//!   A wet texel's corners therefore never dip under its own `bed + depth`, and dry texels (a dam,
//!   a bank) never pull a neighbour's sheet up or down.
//!
//! The old grid put texel centres on tile corners (half a tile off the columns), interpolated
//! depth and bed across 8 m terraces (the sheet dipped under every higher terrace: blue blobs on
//! brown ground) and let dry vertices borrow the highest water within 3 texels (a sloped ramp from
//! the river below a dam up to the reservoir).

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPlugin};
use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages,
};
use bevy::shader::ShaderRef;

use super::camera::PixelWorldCameraFrame;
use super::field::{PixelWorldTerrainField, HEIGHT_STEP, WATER_FILM_M};
use super::PIXEL_WORLD_RENDER_LAYER;
use crate::gui::WorldPresentationMode;
use crate::systems::water::{SurfaceWaterGpuField, DEPTH_SCALE_M};

pub const WATER_FIELD_3D_WGSL: &str = "shaders/water/water_field_3d.wesl";

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct WaterField3dUniform {
    pub time_secs: f32,
    pub zoom_alpha: f32,
    /// depth01² → display units: `DEPTH_SCALE_M * units_per_metre`.
    pub height_scale: f32,
    pub lift: f32,
    /// xy = origin tiles, zw = extent tiles (texture size × tiles per texel).
    pub origin_extent: Vec4,
    /// xy = bed_min_h, bed_range (world Y); zw unused
    pub bed_range: Vec4,
    pub highlights: Vec4,
    pub surface: Vec4,
    pub waves: Vec4,
    pub glints: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct WaterFieldMaterial3d {
    #[uniform(0)]
    pub uniform: WaterField3dUniform,
    #[texture(1)]
    #[sampler(2)]
    pub field: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub bed: Handle<Image>,
    /// Drawn swatches ([`crate::render::water_ink`]).
    #[texture(5)]
    #[sampler(6)]
    pub ink: Option<Handle<Image>>,
    #[texture(7)]
    pub layers: Option<Handle<Image>>,
    pub alpha_mode: AlphaMode,
}

impl Material for WaterFieldMaterial3d {
    fn vertex_shader() -> ShaderRef {
        WATER_FIELD_3D_WGSL.into()
    }

    fn fragment_shader() -> ShaderRef {
        WATER_FIELD_3D_WGSL.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }
}

#[derive(Component)]
pub struct PixelWorldGpuWater;

/// Sheet lift over `bed + depth` (display units) so a film never z-fights its own bed.
pub(crate) const LIFT: f32 = 0.04;
/// A texel draws water from this encoded depth (R, sqrt-encoded) up — the shaders' `WET_R`.
/// The same wet rule as the CPU field and the minimap ([`crate::systems::water::WET_DEPTH_M`],
/// 0.3 m): R = 0.054 is code 14, sqrt(0.3 / 96) rounded down a code. At 0.02 (4 cm) the 3D
/// sheet drew a wide shallow film the minimap showed as dry land.
pub(crate) const WET_R: f32 = 0.054;
/// Worst depth error of the sqrt-encoded 8-bit R channel (metres): half a code at R = 1.
const DEPTH_CODE_ERROR_M: f32 = DEPTH_SCALE_M / 255.0;
/// A vertex with no wet texel around it tucks this far under its lowest bed (nothing draws there).
/// The rule lives in the shader; this CPU mirror only pins it in tests.
#[cfg(test)]
const DRY_TUCK: f32 = 1.0;
/// Thinnest drawn water over a texel's own column as a fraction of `height_scale`
/// ([`WATER_FILM_M`] / [`DEPTH_SCALE_M`]): the shaders' `FILM_FRAC`.
pub(crate) const FILM_FRAC: f32 = WATER_FILM_M / DEPTH_SCALE_M;
/// The bed texture's encode range reaches this far past the terraced `min_h..max_h`: the exact
/// (unterraced) ground sits up to half a terrace away from its column.
const BED_ENCODE_PAD: f32 = HEIGHT_STEP;

/// Bed height `0..=1` as 16 bits in R (high) / G (low) of the bed texture.
fn encode_bed16(bed01: f32) -> [u8; 2] {
    let v = (bed01.clamp(0.0, 1.0) * 65535.0).round() as u16;
    [(v >> 8) as u8, (v & 0xFF) as u8]
}

/// One field texel as the vertex shader reads it: encoded depth `R`, the drawn voxel column top
/// (`bed`) and the exact unterraced ground the depth sits on (`exact`), display units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SheetTexel {
    pub depth01: f32,
    pub bed: f32,
    pub exact: f32,
}

/// Drawn surface of one texel, `None` when dry: the true level `exact + depth01² · height_scale`,
/// at least a film over its own column, plus `LIFT` (the GPU twin of `field::drawn_water_surface`).
#[must_use]
pub(crate) fn texel_surface(t: SheetTexel, height_scale: f32) -> Option<f32> {
    (t.depth01 >= WET_R).then(|| {
        (t.exact + t.depth01 * t.depth01 * height_scale).max(t.bed + FILM_FRAC * height_scale) + LIFT
    })
}

/// Height of a sheet vertex from the (up to four) texels sharing its corner — CPU mirror of
/// `corner_y` in `water_field_3d.wesl`.
///
/// The highest wet surface: every wet texel's quad then sits at or above its own surface on all
/// four corners (no terrace pokes through it), and dry texels have no say. With no wet texel the
/// vertex tucks under the lowest bed.
#[cfg(test)]
#[must_use]
pub(crate) fn corner_surface(texels: &[SheetTexel], height_scale: f32) -> f32 {
    let wet = texels
        .iter()
        .filter_map(|t| texel_surface(*t, height_scale))
        .fold(f32::NEG_INFINITY, f32::max);
    if wet.is_finite() {
        return wet;
    }
    texels.iter().map(|t| t.bed).fold(f32::INFINITY, f32::min) - DRY_TUCK
}

/// CPU-side bound of the drawn water sheet (what `water_field_3d.wesl` does with the field).
///
/// A point draws water only when the texel under it is wet, and its quad's corners carry the
/// highest surface of the texels around them — one texel (`step` tiles) away at most; everything
/// is lifted by [`LIFT`] and the depth and bed codes round. Overlays that must stay above the
/// water (roads, fords, bridge ends) clear this bound instead of the bare `water[]` value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WaterSheetBound {
    /// Cells (Chebyshev, tiles) around a point whose water can make the sheet draw there.
    pub visible: i32,
    /// Cells whose surface the sheet vertices around a point may carry.
    pub reach: i32,
    /// How far the drawn sheet can sit above the CPU `water[]` value (display units).
    pub over: f32,
}

impl WaterSheetBound {
    #[must_use]
    pub(crate) fn of(field: &PixelWorldTerrainField) -> Self {
        let step = crate::systems::water::field_texel_step(field.width, field.height).max(1) as i32;
        let range = (field.max_h - field.min_h).max(0.001) + 2.0 * BED_ENCODE_PAD;
        let bed_code = 0.5 * range / 65535.0;
        Self {
            // A subsampled texel stands for `step` tiles and is read at its first one.
            visible: step,
            reach: 2 * step,
            over: LIFT + DEPTH_CODE_ERROR_M * field.units_per_metre + bed_code,
        }
    }
}

pub struct PixelWorldWaterGpuPlugin;

impl Plugin for PixelWorldWaterGpuPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<WaterFieldMaterial3d>::default())
            .init_resource::<PixelWorldWaterBed>()
            .init_resource::<PixelWorldWaterSheet>()
            .init_resource::<WaterAnimClock>()
            .add_systems(
                PostUpdate,
                (
                    advance_water_anim_clock.before(update_pixel_world_water_material),
                    sync_pixel_world_water_bed.before(sync_pixel_world_gpu_water),
                    update_pixel_world_water_material.after(sync_pixel_world_gpu_water),
                )
                    .in_set(super::PixelWorldViewSet::Layers),
            );
    }
}

/// Display units for depth01 = 1 (`DEPTH_SCALE_M` metres), same units-per-metre as the ground.
fn height_scale(field: &PixelWorldTerrainField) -> f32 {
    DEPTH_SCALE_M * field.units_per_metre
}

/// The water bed texture: exact ground (RG) and drawn voxel column top (BA) under each field
/// texel, 16 bits each on one encode range (sole writer:
/// [`sync_pixel_world_water_bed`]).
#[derive(Resource, Default)]
pub(crate) struct PixelWorldWaterBed {
    image: Option<Handle<Image>>,
    /// Terrain field ground revision the texture was encoded from.
    field_rev: Option<u64>,
    /// `(bed_min, bed_range)` the texture was encoded with — the uniform must match the texture,
    /// not the live field range (which moves with water tops). CLOSE-W1.
    encode: (f32, f32),
    /// Texture is current for the live field and the terrain field is ready.
    ready: bool,
}

/// The water sheet entity, its mesh and material (sole writer: [`sync_pixel_world_gpu_water`]).
#[derive(Resource, Default)]
pub(crate) struct PixelWorldWaterSheet {
    entity: Option<Entity>,
    material: Option<Handle<WaterFieldMaterial3d>>,
    mesh: Option<Handle<Mesh>>,
    /// Geometry key only (not depth revision).
    geom_key: Option<u64>,
}

fn make_bed_image(w: u32, h: u32) -> Image {
    let width = w.max(1);
    let height = h.max(1);
    let mut image = Image {
        texture_descriptor: TextureDescriptor {
            label: Some("pixel_world_water_bed"),
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            mip_level_count: 1,
            sample_count: 1,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        },
        ..default()
    };
    image.data = Some(vec![0u8; 4 * width as usize * height as usize]);
    image.asset_usage = RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD;
    image
}

fn upload_bed_texture(
    images: &mut Assets<Image>,
    handle: &Handle<Image>,
    gpu: &SurfaceWaterGpuField,
    field: &PixelWorldTerrainField,
) -> (f32, f32) {
    let min_h = field.min_h - BED_ENCODE_PAD;
    let range = (field.max_h - field.min_h).max(0.001) + 2.0 * BED_ENCODE_PAD;
    let Some(mut img) = images.get_mut(handle) else {
        return (min_h, range);
    };
    let Some(data) = img.data.as_mut() else {
        return (min_h, range);
    };
    let tw = gpu.width.max(1);
    let th = gpu.height.max(1);
    let step = gpu.step.max(1);
    for tz in 0..th {
        for tx in 0..tw {
            let wx = gpu.origin_x + (tx * step) as i32;
            let wz = gpu.origin_z + (tz * step) as i32;
            let (bed, exact) = field
                .index(wx, wz)
                .map(|i| (field.ground[i], field.ground_exact.get(i).copied().unwrap_or(field.ground[i])))
                .unwrap_or((min_h, min_h));
            let [ehi, elo] = encode_bed16((exact - min_h) / range);
            let [hi, lo] = encode_bed16((bed - min_h) / range);
            let o = ((tz * tw + tx) * 4) as usize;
            if o + 3 < data.len() {
                data[o] = ehi;
                data[o + 1] = elo;
                data[o + 2] = hi;
                data[o + 3] = lo;
            }
        }
    }
    img.asset_usage = RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD;
    (min_h, range)
}

/// Static grid in local XZ with one vertex per texel **corner** (`(tw + 1) × (th + 1)`), so
/// texel `(tx, tz)` is exactly the quad over tiles `origin + t·step .. origin + (t + 1)·step` — the
/// voxel columns it stands for. UV = corner / texture size; Y is set in the vertex shader.
fn build_static_water_grid(gpu: &SurfaceWaterGpuField) -> Mesh {
    let tw = gpu.width.max(1);
    let th = gpu.height.max(1);
    let step = gpu.step.max(1) as f32;
    let (ox, oz) = (gpu.origin_x as f32, gpu.origin_z as f32);
    let (vw, vh) = (tw + 1, th + 1);
    let n = (vw * vh) as usize;
    let mut positions: Vec<[f32; 3]> = Vec::with_capacity(n);
    let mut uvs: Vec<[f32; 2]> = Vec::with_capacity(n);
    for cz in 0..vh {
        for cx in 0..vw {
            let wx = ox + cx as f32 * step;
            let wz = oz + cz as f32 * step;
            positions.push([wx, 0.0, -wz]);
            uvs.push([cx as f32 / tw as f32, cz as f32 / th as f32]);
        }
    }
    let mut indices: Vec<u32> = Vec::with_capacity((tw * th * 6) as usize);
    for tz in 0..th {
        for tx in 0..tw {
            let a = tz * vw + tx;
            let (b, c, d) = (a + 1, a + vw + 1, a + vw);
            // Counter-clockwise seen from +Y (mesh Z = -tile y).
            indices.extend([a, b, c, a, c, d]);
        }
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; n]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// Keep the bed texture on the live field's texture size and terrain ground revision.
pub(crate) fn sync_pixel_world_water_bed(
    field: Res<PixelWorldTerrainField>,
    gpu: Option<Res<SurfaceWaterGpuField>>,
    mut images: ResMut<Assets<Image>>,
    mut bed: ResMut<PixelWorldWaterBed>,
) {
    let Some(gpu) = gpu.filter(|g| g.wired && g.width > 0 && g.height > 0) else {
        bed.ready = false;
        return;
    };
    if !field.is_ready() {
        bed.ready = false;
        return;
    }
    let (w, h) = (gpu.width.max(1), gpu.height.max(1));
    let sized = bed
        .image
        .as_ref()
        .and_then(|hd| images.get(hd))
        .is_some_and(|img| img.width() == w && img.height() == h);
    if !sized {
        bed.image = Some(images.add(make_bed_image(w, h)));
        bed.field_rev = None;
    }
    if bed.field_rev != Some(field.ground_revision) {
        let handle = bed.image.clone().unwrap_or_default();
        bed.encode = upload_bed_texture(images.as_mut(), &handle, gpu.as_ref(), field.as_ref());
        bed.field_rev = Some(field.ground_revision);
    }
    bed.ready = true;
}

/// Spawn / show / hide the sheet entity and rebuild its grid when the field ROI changes.
pub(crate) fn sync_pixel_world_gpu_water(
    mut commands: Commands,
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    gpu: Option<Res<SurfaceWaterGpuField>>,
    bed: Res<PixelWorldWaterBed>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<WaterFieldMaterial3d>>,
    mut sheet: ResMut<PixelWorldWaterSheet>,
) {
    let on = mode.as_deref().is_some_and(|m| m.is_pixel_world()) && cam.active && bed.ready;
    let Some(gpu) = gpu.filter(|g| g.wired && g.wet_texels > 0 && g.image != Handle::default())
    else {
        hide(&mut commands, &sheet);
        sheet.geom_key = None;
        return;
    };
    let Some(bed_image) = bed.image.clone().filter(|_| on) else {
        hide(&mut commands, &sheet);
        return;
    };

    let geom_key = ((gpu.width as u64) << 40)
        ^ ((gpu.height as u64) << 20)
        ^ ((gpu.step as u64) << 10)
        ^ (gpu.origin_x as u64).wrapping_mul(0x9E37)
        ^ (gpu.origin_z as u64).wrapping_mul(0x85EB);
    if sheet.geom_key == Some(geom_key) {
        if let Some(e) = sheet.entity {
            commands.entity(e).try_insert(Visibility::Inherited);
        }
        return;
    }
    sheet.geom_key = Some(geom_key);
    let mesh = build_static_water_grid(gpu.as_ref());
    let mesh_handle = match sheet.mesh.clone() {
        Some(h) => {
            if let Some(mut m) = meshes.get_mut(&h) {
                *m = mesh;
            }
            h
        }
        None => {
            let h = meshes.add(mesh);
            sheet.mesh = Some(h.clone());
            h
        }
    };
    // Uniforms are filled every frame by `update_pixel_world_water_material`.
    let mat = sheet
        .material
        .get_or_insert_with(|| {
            materials.add(WaterFieldMaterial3d {
                uniform: WaterField3dUniform::default(),
                field: gpu.image.clone(),
                bed: bed_image.clone(),
                ink: None,
                layers: None,
                alpha_mode: AlphaMode::Blend,
            })
        })
        .clone();
    match sheet.entity {
        Some(e) => {
            commands.entity(e).try_insert((
                Mesh3d(mesh_handle),
                MeshMaterial3d(mat),
                Visibility::Inherited,
            ));
        }
        None => {
            sheet.entity = Some(
                commands
                    .spawn((
                        PixelWorldGpuWater,
                        // Flat y=0 grid displaced in the vertex shader: its mesh Aabb sits far
                        // below the drawn surface, so CPU frustum culling dropped it.
                        NoFrustumCulling,
                        Mesh3d(mesh_handle),
                        MeshMaterial3d(mat),
                        Transform::IDENTITY,
                        Visibility::Inherited,
                        RenderLayers::layer(PIXEL_WORLD_RENDER_LAYER),
                        Pickable::IGNORE,
                    ))
                    .id(),
            );
        }
    }
}

/// Water ripples run at most this many times wall speed. The shared presentation clock follows
/// fast-forward up to 20x; at that rate the 2.4 s flow cycle repeats ~8 times a second and the
/// pattern sweeps ~24 tiles/s, which reads as strobing, not water.
pub(crate) const WATER_ANIM_SPEED_CAP: f32 = 3.0;
/// The water clock wraps here (a multiple of every flow-look period: 2.4 s, 7.2 s slicks).
const WATER_ANIM_WRAP_S: f32 = 720.0;

/// Water animation time (presentation only; sole writer: [`advance_water_anim_clock`]).
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct WaterAnimClock {
    pub secs: f32,
    last_visual: Option<f32>,
}

impl WaterAnimClock {
    /// Advance by the presentation clock's step (0 while paused), capped at
    /// [`WATER_ANIM_SPEED_CAP`] x the frame's wall time. Handles the presentation clock's wrap.
    pub(crate) fn advance(&mut self, visual_secs: f32, wall_dt: f32) {
        let step = match self.last_visual {
            Some(prev) if visual_secs >= prev => visual_secs - prev,
            // Wrapped (or first frame): count one wall frame at most.
            Some(_) => wall_dt,
            None => 0.0,
        };
        self.last_visual = Some(visual_secs);
        let step = step.min(wall_dt.max(0.0) * WATER_ANIM_SPEED_CAP);
        self.secs = (self.secs + step) % WATER_ANIM_WRAP_S;
    }
}

/// Follow the shared presentation clock, capped for water (see [`WATER_ANIM_SPEED_CAP`]).
pub(crate) fn advance_water_anim_clock(
    visual: Res<crate::systems::sim_control::SimVisualTime>,
    time: Res<Time<Real>>,
    mut clock: ResMut<WaterAnimClock>,
    motion: Option<Res<crate::gui::ReducedMotionSettings>>,
) {
    // Keep sampling visual time while still so resuming never catches up.
    let dt = if super::motion_still(motion.as_deref()) { 0.0 } else { time.delta_secs() };
    clock.advance(visual.secs, dt);
}

/// Per-frame material inputs: clock, zoom, field / bed handles and their encodings.
pub(crate) fn update_pixel_world_water_material(
    time: Res<WaterAnimClock>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    gpu: Option<Res<SurfaceWaterGpuField>>,
    bed: Res<PixelWorldWaterBed>,
    sheet: Res<PixelWorldWaterSheet>,
    ink: Option<Res<crate::render::water_ink::WaterInk>>,
    mut materials: ResMut<Assets<WaterFieldMaterial3d>>,
) {
    let (Some(gpu), Some(h), Some(bed_image)) = (gpu, sheet.material.as_ref(), bed.image.as_ref())
    else {
        return;
    };
    if !bed.ready {
        return;
    }
    let Some(mut m) = materials.get_mut(h) else {
        return;
    };
    let (bed_min, bed_range) = bed.encode;
    m.uniform = WaterField3dUniform {
        time_secs: time.secs,
        zoom_alpha: (cam.px_per_tile / 16.0).clamp(0.25, 1.0),
        height_scale: height_scale(field.as_ref()),
        lift: LIFT,
        origin_extent: Vec4::new(
            gpu.origin_x as f32,
            gpu.origin_z as f32,
            (gpu.width.max(1) * gpu.step.max(1)) as f32,
            (gpu.height.max(1) * gpu.step.max(1)) as f32,
        ),
        bed_range: Vec4::new(bed_min, bed_range, 0.0, 0.0),
        highlights: ink.as_ref().map_or(Vec4::new(0.15, 0.15, 0.15, 0.55), |i| i.highlights),
        waves: ink.as_ref().map_or(Vec4::ZERO, |i| i.waves),
        glints: ink.as_ref().map_or(Vec4::ZERO, |i| i.glints),
        surface: ink.as_ref().map_or(Vec4::new(0., 0.5, 0.5, 0.5), |i| i.surface),
    };
    if m.field != gpu.image {
        m.field = gpu.image.clone();
    }
    if &m.bed != bed_image {
        m.bed = bed_image.clone();
    }
    if let Some(ink) = ink.filter(|i| m.ink.as_ref() != Some(&i.image)) {
        m.layers = Some(ink.layers.clone());
        m.ink = Some(ink.image.clone());
    }
}

/// Debug attribution of the drawn water sheet (sim dump `water_render`): whether each link of
/// field -> GPU texture -> bed texture -> sheet entity holds, and whether the bed texture the
/// sheet rides on matches the ground the voxels draw (a stale bed puts the sheet under the
/// terrain, where it never shows).
#[derive(Debug, Clone, Default)]
pub(crate) struct WaterSheetProbe {
    pub gpu_wired: bool,
    pub wet_texels: u32,
    pub texture: (u32, u32, u32),
    pub bed_ready: bool,
    pub bed_current: bool,
    pub sheet_spawned: bool,
    pub sheet_visible: Option<bool>,
    pub bed_encode: (f32, f32),
    pub field_h: (f32, f32),
    /// Largest |bed texture - drawn ground| over wet texels (metres).
    pub bed_err_max_m: f32,
    /// Wet texels whose drawn surface sits under the highest drawn ground of its own tiles.
    pub wet_under_ground: u32,
    pub wet_checked: u32,
}

pub(crate) fn probe_water_sheet(
    field: &PixelWorldTerrainField,
    gpu: &SurfaceWaterGpuField,
    bed: &PixelWorldWaterBed,
    sheet: &PixelWorldWaterSheet,
    images: &Assets<Image>,
    visible: Option<bool>,
) -> WaterSheetProbe {
    let mut p = WaterSheetProbe {
        gpu_wired: gpu.wired,
        wet_texels: gpu.wet_texels,
        texture: (gpu.width, gpu.height, gpu.step),
        bed_ready: bed.ready,
        bed_current: bed.field_rev == Some(field.ground_revision),
        sheet_spawned: sheet.entity.is_some(),
        sheet_visible: visible,
        bed_encode: bed.encode,
        field_h: (field.min_h, field.max_h),
        ..Default::default()
    };
    let (Some(fimg), Some(bimg)) = (
        images.get(&gpu.image).and_then(|i| i.data.as_ref()),
        bed.image.as_ref().and_then(|h| images.get(h)).and_then(|i| i.data.as_ref()),
    ) else {
        return p;
    };
    let upm = field.units_per_metre.max(1e-6);
    let hs = height_scale(field);
    let step = gpu.step.max(1);
    for tz in 0..gpu.height {
        for tx in 0..gpu.width {
            let o = ((tz * gpu.width + tx) * 4) as usize;
            let (Some(&r), Some(&[ehi, elo, hi, lo])) = (fimg.get(o), bimg.get(o..o + 4).and_then(|b| <&[u8; 4]>::try_from(b).ok())) else { continue };
            let depth01 = f32::from(r) / 255.0;
            if depth01 < WET_R {
                continue;
            }
            let (wx, wz) = (gpu.origin_x + (tx * step) as i32, gpu.origin_z + (tz * step) as i32);
            let Some(i) = field.index(wx, wz) else { continue };
            let decode = |h: u8, l: u8| bed.encode.0 + (f32::from(h) * 256.0 + f32::from(l)) / 65535.0 * bed.encode.1;
            let (bed_y, exact) = (decode(hi, lo), decode(ehi, elo));
            p.bed_err_max_m = p.bed_err_max_m.max((bed_y - field.ground[i]).abs() / upm);
            let surface = texel_surface(SheetTexel { depth01, bed: bed_y, exact }, hs).unwrap_or(f32::NEG_INFINITY);
            if surface < field.ground[i] {
                p.wet_under_ground += 1;
            }
            p.wet_checked += 1;
        }
    }
    p
}

fn hide(commands: &mut Commands, sheet: &PixelWorldWaterSheet) {
    if let Some(e) = sheet.entity {
        commands.entity(e).try_insert(Visibility::Hidden);
    }
}

#[cfg(test)]
#[path = "water_gpu_tests.rs"]
mod tests;
