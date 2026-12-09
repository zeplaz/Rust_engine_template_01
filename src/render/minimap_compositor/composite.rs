//! Overlay heat uploads + terrain storage sync for WGSL compute dispatch.

use bevy::asset::RenderAssetUsages;
use bevy::math::{IVec2, UVec2};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_resource::ExtractResource;
use bevy::render::render_resource::{
    Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
};

use crate::construction::site_phase_tile_instances::ConstructionPhaseGpuChannel;
use crate::gui::MapViewInstances;
use crate::render::{
    extraction::VegetationExtractFrame, EcologyVisualSnapshot, LogisticsVisualSnapshot,
    SharedOverlayFieldBuffers, TileWorldFallbackState,
};
use crate::render::extraction::visual_domain_snapshots::MinimapOperationalSnapshot;
use crate::strategic::{ConstructionPhase, CorridorConstructionBook};
use crate::systems::sim_frame_delta::CommittedSimReplayRing;
use crate::systems::transport::{TransportEdgeDirectory, TransportEdgeId, TransportEdgeMeta};

const M3_UNIT_MARKER_CAP: usize = 8;

pub const MINIMAP_COMPOSITE_SHADER: &str = "shaders/minimap/minimap_composite.wgsl";

const STORAGE_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

#[must_use]
pub fn minimap_storage_rgba_image(width: u32, height: u32, label: &'static str) -> Image {
    let size = Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let mut image = Image {
        texture_descriptor: TextureDescriptor {
            label: Some(label),
            size,
            dimension: TextureDimension::D2,
            format: STORAGE_FORMAT,
            mip_level_count: 1,
            sample_count: 1,
            usage: TextureUsages::TEXTURE_BINDING
                | TextureUsages::COPY_DST
                | TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        },
        ..default()
    };
    image.asset_usage = RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD;
    image.data = Some(vec![0; 4 * width as usize * height as usize]);
    image
}

#[derive(Resource, Debug, Default, ExtractResource, Clone)]
#[extract_app(RenderApp)]
pub struct MinimapCompositeHeatTextures {
    pub terrain: Handle<Image>,
    pub fire: Handle<Image>,
    pub logistics: Handle<Image>,
    pub construction: Handle<Image>,
    pub ecology: Handle<Image>,
    pub fow: Handle<Image>,
    pub ew: Handle<Image>,
    pub extent: UVec2,
}

#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct MinimapCompositeParamsGpu {
    pub fire_heat_enabled: u32,
    pub logistics_heat_enabled: u32,
    pub construction_heat_enabled: u32,
    pub ecology_heat_enabled: u32,
    pub overlay_revision: u64,
    pub logistics_rows: u32,
    pub construction_rows: u32,
    pub ecology_rows: u32,
    pub fow_heat_enabled: u32,
    pub ew_heat_enabled: u32,
    pub fow_rows: u32,
    pub ew_rows: u32,
    /// 1 = read land from `MinimapCompositeDispatch::terrain` (the GPU world bake) on the GPU;
    /// the bake has no CPU pixels to copy into the terrain storage texture.
    pub terrain_from_bake: u32,
    /// 1 = blend the live water layer (`MinimapWaterTexture`).
    pub water_enabled: u32,
}

#[derive(Resource, Debug, Default, ExtractResource, Clone)]
#[extract_app(RenderApp)]
pub struct MinimapCompositeDispatch {
    /// Monotonic stamp for render-world dedup (0 = idle). Replaces sticky `pending=true` overflow.
    pub commit_stamp: u64,
    pub terrain: Handle<Image>,
    pub output: Handle<Image>,
    pub params: MinimapCompositeParamsGpu,
}

impl MinimapCompositeDispatch {
    #[inline]
    pub fn has_commit(&self) -> bool {
        self.commit_stamp > 0
    }
}

fn fire_heat_at_chunk(
    coord: IVec2,
    overlay: Option<&SharedOverlayFieldBuffers>,
    map_views: &MapViewInstances,
) -> f32 {
    if !map_views.minimap.overlays.fire_heat {
        return 0.0;
    }
    overlay
        .and_then(|o| o.chunk_fire_heat.get(&coord).copied())
        .unwrap_or(0.0)
}

#[inline]
fn construction_phase_strength(phase: ConstructionPhase, progress: f32) -> f32 {
    match phase {
        ConstructionPhase::Planned => 0.55,
        ConstructionPhase::InProgress => 0.35 + progress.clamp(0.0, 1.0) * 0.65,
        ConstructionPhase::Completed => 0.0,
    }
}

/// Sample an edge polyline in world XZ at fraction `t` (0 = head, 1 = tail).
#[must_use]
fn edge_sample_xz(meta: &TransportEdgeMeta, t: f32) -> Option<(f32, f32)> {
    let pts = &meta.control_points;
    if pts.len() < 2 {
        return None;
    }
    let head = pts[0];
    let tail = *pts.last()?;
    let t = t.clamp(0.0, 1.0);
    Some((
        head[0] + (tail[0] - head[0]) * t,
        head[2] + (tail[2] - head[2]) * t,
    ))
}

#[must_use]
fn world_xz_to_tex(x: f32, z: f32, world_w: u32, world_h: u32, tex_w: u32, tex_h: u32) -> (u32, u32) {
    let ww = world_w.max(1) as f32;
    let hh = world_h.max(1) as f32;
    let tw = tex_w.max(1);
    let th = tex_h.max(1);
    let px = ((x / ww) * tw as f32).floor().clamp(0.0, (tw - 1) as f32) as u32;
    let py = ((z / hh) * th as f32).floor().clamp(0.0, (th - 1) as f32) as u32;
    (px, py)
}

fn fill_construction_heat_from_book(
    out: &mut [u8],
    w: u32,
    h: u32,
    book: Option<&CorridorConstructionBook>,
    directory: Option<&TransportEdgeDirectory>,
    world_size: (u32, u32),
    enabled: bool,
) -> u32 {
    if !enabled {
        return 0;
    }
    let Some(book) = book else {
        return 0;
    };
    let Some(directory) = directory else {
        return 0;
    };
    let ww = w.max(1);
    let hh = h.max(1);
    let mut active = 0u32;
    for row in book.rows.values() {
        if row.phase == ConstructionPhase::Completed {
            continue;
        }
        let Some(meta) = directory.by_edge.get(&row.edge_id) else {
            continue;
        };
        let Some((x, z)) = edge_sample_xz(meta, 0.5) else {
            continue;
        };
        active = active.saturating_add(1);
        let (px, py) = world_xz_to_tex(x, z, world_size.0, world_size.1, ww, hh);
        let v = (construction_phase_strength(row.phase, row.progress) * 255.0) as u8;
        let i = ((py * ww + px) * 4) as usize;
        if i < out.len() {
            out[i] = out[i].saturating_add(v);
        }
    }
    active
}

fn fill_ecology_heat_from_snapshot(
    out: &mut [u8],
    w: u32,
    h: u32,
    ecology: Option<&EcologyVisualSnapshot>,
    enabled: bool,
    world_size: (u32, u32),
) -> u32 {
    if !enabled {
        return 0;
    }
    let Some(eco) = ecology else {
        return 0;
    };
    if eco.chunk_rows.is_empty() {
        return 0;
    }
    let ww = w.max(1);
    let hh = h.max(1);
    let world_w = world_size.0.max(1);
    let world_h = world_size.1.max(1);
    for row in &eco.chunk_rows {
        let idx = row.x.max(0.0) as u32;
        let cx = idx % world_w;
        let cy = (idx / world_w) % world_h;
        let px = (cx * ww / world_w).min(ww.saturating_sub(1));
        let py = (cy * hh / world_h).min(hh.saturating_sub(1));
        let biomass = (row.y.clamp(0.0, 1.0) * 255.0) as u8;
        let risk = (row.z.clamp(0.0, 1.0) * 255.0) as u8;
        let base = ((py * ww + px) * 4) as usize;
        if base + 2 < out.len() {
            out[base + 1] = out[base + 1].saturating_add(biomass);
            out[base + 2] = out[base + 2].saturating_add(risk);
        }
    }
    eco.ecology_chunk_count.max(eco.chunk_rows.len() as u32)
}

/// **VEG-MINIMAP-BURN-MERGE-001** — burn `veg_burn_*` rows override ecology topology tint (Q4a).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct VegEcologyBurnMerge {
    pub veg_burn_rows: u32,
    pub burn_overrides_topology: bool,
}

#[must_use]
pub fn merge_veg_extract_burn_into_ecology_heat(
    out: &mut [u8],
    w: u32,
    h: u32,
    veg: Option<&VegetationExtractFrame>,
    enabled: bool,
    chunk_dims: (u32, u32),
) -> VegEcologyBurnMerge {
    let mut stats = VegEcologyBurnMerge::default();
    if !enabled {
        return stats;
    }
    let Some(veg) = veg else {
        return stats;
    };
    let cw = chunk_dims.0.max(1);
    let ch = chunk_dims.1.max(1);
    for row in &veg.rows {
        if !row.burn_active || !row.variant_key.starts_with("veg_burn_") {
            continue;
        }
        stats.veg_burn_rows = stats.veg_burn_rows.saturating_add(1);
        let cx = row.coord.x.rem_euclid(cw as i32) as u32;
        let cy = row.coord.y.rem_euclid(ch as i32) as u32;
        let px = (cx * w / cw).min(w.saturating_sub(1));
        let py = (cy * h / ch).min(h.saturating_sub(1));
        let base = ((py * w + px) * 4) as usize;
        if base + 2 >= out.len() {
            continue;
        }
        let had_topology = out[base + 1] > 0 || out[base + 2] > 0;
        if had_topology {
            stats.burn_overrides_topology = true;
        }
        let burn_strength = ((u16::from(row.frame_index) + 1) * 255 / 8) as u8;
        out[base] = burn_strength.max(out[base]);
        out[base + 1] = 0;
        out[base + 2] = burn_strength;
    }
    stats
}

fn fill_operational_heat_layers(
    fow_out: &mut [u8],
    ew_out: &mut [u8],
    w: u32,
    h: u32,
    operational: Option<&MinimapOperationalSnapshot>,
    fow_enabled: bool,
    ew_enabled: bool,
) -> (u32, u32) {
    let mut fow_rows = 0u32;
    let mut ew_rows = 0u32;
    if !fow_enabled && !ew_enabled {
        return (fow_rows, ew_rows);
    }
    let Some(op) = operational else {
        return (fow_rows, ew_rows);
    };
    if op.chunk_samples.is_empty() {
        return (fow_rows, ew_rows);
    }
    let ww = w.max(1);
    let hh = h.max(1);
    for &(cx, cy, fow_veil, ew) in &op.chunk_samples {
        let x = (cx as u32) % ww;
        let y = (cy as u32) % hh;
        let base = ((y * ww + x) * 4) as usize;
        if fow_enabled && fow_veil > 0.0 && base < fow_out.len() {
            let v = (fow_veil.clamp(0.0, 1.0) * 255.0) as u8;
            fow_out[base] = fow_out[base].saturating_add(v);
            fow_rows = fow_rows.saturating_add(1);
        }
        if ew_enabled && ew > 0.0 && base + 1 < ew_out.len() {
            let v = (ew.clamp(0.0, 1.0) * 255.0) as u8;
            ew_out[base + 1] = ew_out[base + 1].saturating_add(v);
            ew_rows = ew_rows.saturating_add(1);
        }
    }
    (fow_rows, ew_rows)
}

fn paint_unit_markers(
    ew_out: &mut [u8],
    w: u32,
    h: u32,
    operational: Option<&MinimapOperationalSnapshot>,
    enabled: bool,
) -> u32 {
    if !enabled {
        return 0;
    }
    let Some(op) = operational else {
        return 0;
    };
    let ww = w.max(1);
    let hh = h.max(1);
    let mut count = 0u32;
    for &(cx, cy) in op.unit_markers.iter().take(M3_UNIT_MARKER_CAP) {
        let x = cx % ww;
        let y = cy % hh;
        let base = ((y * ww + x) * 4) as usize;
        if base + 1 < ew_out.len() {
            ew_out[base + 1] = ew_out[base + 1].saturating_add(200);
            count = count.saturating_add(1);
        }
    }
    count
}

fn paint_replay_scrub(
    fow_out: &mut [u8],
    w: u32,
    h: u32,
    replay: Option<&CommittedSimReplayRing>,
    enabled: bool,
) -> bool {
    if !enabled {
        return false;
    }
    let Some(ring) = replay else {
        return false;
    };
    if ring.stamps.len() < 2 {
        return false;
    }
    let ww = w.max(1);
    let hh = h.max(1);
    let x = (ww * 2 / 3).min(ww.saturating_sub(1));
    for y in 0..hh {
        let base = ((y * ww + x) * 4) as usize;
        if base < fow_out.len() {
            fow_out[base] = fow_out[base].saturating_add(102);
        }
    }
    true
}

fn fill_logistics_heat_from_snapshot(
    out: &mut [u8],
    w: u32,
    h: u32,
    logistics: Option<&LogisticsVisualSnapshot>,
    directory: Option<&TransportEdgeDirectory>,
    world_size: (u32, u32),
    enabled: bool,
) {
    if !enabled {
        return;
    }
    let Some(log) = logistics else {
        return;
    };
    let Some(directory) = directory else {
        return;
    };
    let ww = w.max(1);
    let hh = h.max(1);
    for (i, &(edge_id, traffic)) in log.edge_rows.iter().enumerate() {
        let haul = log.haul_marker_t.get(i).copied().unwrap_or(0.0);
        let Some((x, y, v)) =
            haul_heat_pixel(edge_id, traffic, haul, directory, world_size, ww, hh)
        else {
            continue;
        };
        let i = ((y * ww + x) * 4 + 1) as usize;
        if i < out.len() {
            out[i] = out[i].saturating_add(v);
        }
    }
}

fn haul_heat_pixel(
    edge_id: u32,
    traffic: f32,
    haul: f32,
    directory: &TransportEdgeDirectory,
    world_size: (u32, u32),
    ww: u32,
    hh: u32,
) -> Option<(u32, u32, u8)> {
    let meta = directory.by_edge.get(&TransportEdgeId(u64::from(edge_id)))?;
    let t = if traffic <= 0.0 {
        0.0
    } else {
        haul.clamp(0.0, 1.0)
    };
    let (x, z) = edge_sample_xz(meta, t)?;
    let (px, py) = world_xz_to_tex(x, z, world_size.0, world_size.1, ww, hh);
    let v = if traffic <= 0.0 {
        1
    } else {
        (traffic.clamp(0.0, 1.0) * 255.0) as u8
    };
    Some((px, py, v.max(1)))
}

pub(crate) fn ensure_heat_textures(
    images: &mut Assets<Image>,
    heat: &mut MinimapCompositeHeatTextures,
    extent: UVec2,
) {
    if heat.extent != extent
        || heat.terrain == Handle::default()
        || heat.construction == Handle::default()
        || heat.ecology == Handle::default()
        || heat.fow == Handle::default()
        || heat.ew == Handle::default()
        || images.get(&heat.terrain).is_none()
    {
        heat.terrain = images.add(minimap_storage_rgba_image(extent.x, extent.y, "minimap_terrain_storage"));
        heat.fire = images.add(minimap_storage_rgba_image(extent.x, extent.y, "minimap_fire_heat"));
        heat.logistics =
            images.add(minimap_storage_rgba_image(extent.x, extent.y, "minimap_logistics_heat"));
        heat.construction =
            images.add(minimap_storage_rgba_image(extent.x, extent.y, "minimap_construction_heat"));
        heat.ecology =
            images.add(minimap_storage_rgba_image(extent.x, extent.y, "minimap_ecology_heat"));
        heat.fow = images.add(minimap_storage_rgba_image(extent.x, extent.y, "minimap_fow_veil"));
        heat.ew = images.add(minimap_storage_rgba_image(extent.x, extent.y, "minimap_ew_stress"));
        heat.extent = extent;
    }
}

fn fill_heat_layer(
    out: &mut [u8],
    w: u32,
    h: u32,
    channel: usize,
    sample: impl Fn(u32, u32) -> f32,
) {
    for y in 0..h {
        for x in 0..w {
            let v = (sample(x, y).clamp(0.0, 1.0) * 255.0) as u8;
            let i = ((y * w + x) * 4 + channel as u32) as usize;
            if i < out.len() {
                out[i] = v;
            }
        }
    }
}

/// Stretch W3 weather overlay (cloud→G, rain→B) into the ecology heat buffer for compositor wash.
fn fill_weather_wash_from_overlay_frame(
    out: &mut [u8],
    w: u32,
    h: u32,
    images: &Assets<Image>,
    frame: Option<&crate::gui::OverlayFieldFrame>,
) -> u32 {
    let Some(frame) = frame else {
        return 0;
    };
    let Some(handle) = frame.fields.get(&crate::gui::OverlayChannel::Wind) else {
        return 0;
    };
    let Some(img) = images.get(handle) else {
        return 0;
    };
    let Some(src) = img.data.as_ref() else {
        return 0;
    };
    let sw = img.width().max(1);
    let sh = img.height().max(1);
    let mut rows = 0u32;
    for y in 0..h {
        for x in 0..w {
            let sx = (x * sw / w.max(1)).min(sw - 1);
            let sy = (y * sh / h.max(1)).min(sh - 1);
            let si = ((sy * sw + sx) * 4) as usize;
            if si + 3 >= src.len() {
                continue;
            }
            let cloud = src[si] as f32 / 255.0;
            let rain = src[si + 1] as f32 / 255.0;
            if cloud + rain < 0.04 {
                continue;
            }
            rows += 1;
            let i = ((y * w + x) * 4) as usize;
            if i + 2 < out.len() {
                // Cool wash: boost G/B (ecology compositor already tints from those).
                out[i + 1] = out[i + 1].max((cloud * 180.0) as u8);
                out[i + 2] = out[i + 2].max((rain * 200.0) as u8);
            }
        }
    }
    rows
}

/// Optional overlay + view inputs for [`upload_minimap_heat_textures`] (helper, not a system).
pub struct MinimapHeatUploadSources<'a> {
    pub overlay: Option<&'a SharedOverlayFieldBuffers>,
    pub logistics: Option<&'a LogisticsVisualSnapshot>,
    pub construction_book: Option<&'a CorridorConstructionBook>,
    pub edge_directory: Option<&'a TransportEdgeDirectory>,
    pub ecology: Option<&'a EcologyVisualSnapshot>,
    pub operational: Option<&'a MinimapOperationalSnapshot>,
    pub construction_channel: Option<&'a ConstructionPhaseGpuChannel>,
    pub replay: Option<&'a CommittedSimReplayRing>,
    pub veg_extract: Option<&'a VegetationExtractFrame>,
    pub weather_frame: Option<&'a crate::gui::OverlayFieldFrame>,
    pub map_views: &'a MapViewInstances,
    pub fallback: &'a TileWorldFallbackState,
    pub extent: UVec2,
}

/// Upload fire + logistics heat R8 into storage textures (no terrain composite on CPU).
pub fn upload_minimap_heat_textures(
    images: &mut Assets<Image>,
    heat: &mut MinimapCompositeHeatTextures,
    sources: &MinimapHeatUploadSources<'_>,
) -> (
    bool,
    u32,
    u32,
    u32,
    u32,
    u32,
    u32,
    bool,
    VegEcologyBurnMerge,
) {
    let extent = sources.extent;
    let map_views = sources.map_views;
    let fallback = sources.fallback;
    let overlay = sources.overlay;
    let logistics = sources.logistics;
    let construction_book = sources.construction_book;
    let edge_directory = sources.edge_directory;
    let ecology = sources.ecology;
    let operational = sources.operational;
    let construction_channel = sources.construction_channel;
    let replay = sources.replay;
    let veg_extract = sources.veg_extract;
    let weather_frame = sources.weather_frame;

    ensure_heat_textures(images, heat, extent);
    let w = extent.x;
    let h = extent.y;
    let chunk_count = (fallback.last_w.max(1), fallback.last_h.max(1));
    let world_size = chunk_count;

    let mut fire_buf = vec![0u8; (w * h * 4) as usize];
    if map_views.minimap.overlays.fire_heat {
        fill_heat_layer(&mut fire_buf, w, h, 0, |x, y| {
            let cx = (x * chunk_count.0 / w.max(1)) as i32;
            let cy = (y * chunk_count.1 / h.max(1)) as i32;
            fire_heat_at_chunk(IVec2::new(cx, cy), overlay, map_views)
        });
    }

    let mut log_buf = vec![0u8; (w * h * 4) as usize];
    if map_views.minimap.overlays.logistics_heat {
        fill_logistics_heat_from_snapshot(
            &mut log_buf,
            w,
            h,
            logistics,
            edge_directory,
            world_size,
            true,
        );
    }
    let logistics_rows = if map_views.minimap.overlays.logistics_heat {
        logistics.map(|l| l.active_overlay_rows).unwrap_or(0)
    } else {
        0
    };

    let mut construction_buf = vec![0u8; (w * h * 4) as usize];
    let mut construction_rows = 0u32;
    if map_views.minimap.overlays.construction_heat {
        construction_rows = fill_construction_heat_from_book(
            &mut construction_buf,
            w,
            h,
            construction_book,
            edge_directory,
            world_size,
            true,
        );
        if let Some(channel) = construction_channel {
            if channel.active {
                construction_rows = construction_rows.max(channel.instance_count);
            }
        }
    }

    let mut ecology_buf = vec![0u8; (w * h * 4) as usize];
    let mut ecology_rows = 0u32;
    let mut veg_merge = VegEcologyBurnMerge::default();
    if map_views.minimap.overlays.ecology_heat {
        ecology_rows = fill_ecology_heat_from_snapshot(
            &mut ecology_buf,
            w,
            h,
            ecology,
            true,
            chunk_count,
        );
        veg_merge = merge_veg_extract_burn_into_ecology_heat(
            &mut ecology_buf,
            w,
            h,
            veg_extract,
            true,
            chunk_count,
        );
    }
    if map_views.minimap.overlays.weather {
        let wx_rows =
            fill_weather_wash_from_overlay_frame(&mut ecology_buf, w, h, images, weather_frame);
        ecology_rows = ecology_rows.max(wx_rows);
    }

    if let Some(mut img) = images.get_mut(&heat.fire) {
        img.data = Some(fire_buf);
    }
    if let Some(mut img) = images.get_mut(&heat.logistics) {
        img.data = Some(log_buf);
    }
    if let Some(mut img) = images.get_mut(&heat.construction) {
        img.data = Some(construction_buf);
    }
    if let Some(mut img) = images.get_mut(&heat.ecology) {
        img.data = Some(ecology_buf);
    }

    let mut fow_buf = vec![0u8; (w * h * 4) as usize];
    let mut ew_buf = vec![0u8; (w * h * 4) as usize];
    let (fow_rows, ew_rows) = fill_operational_heat_layers(
        &mut fow_buf,
        &mut ew_buf,
        w,
        h,
        operational,
        map_views.minimap.overlays.fow,
        map_views.minimap.overlays.ew,
    );
    let unit_marker_rows = paint_unit_markers(
        &mut ew_buf,
        w,
        h,
        operational,
        map_views.minimap.overlays.units,
    );
    let replay_scrub_enabled = paint_replay_scrub(
        &mut fow_buf,
        w,
        h,
        replay,
        map_views.minimap.overlays.replay_scrub,
    );
    if let Some(mut img) = images.get_mut(&heat.fow) {
        img.data = Some(fow_buf);
    }
    if let Some(mut img) = images.get_mut(&heat.ew) {
        img.data = Some(ew_buf);
    }
    (
        true,
        logistics_rows,
        construction_rows,
        ecology_rows,
        fow_rows,
        ew_rows,
        unit_marker_rows,
        replay_scrub_enabled,
        veg_merge,
    )
}

/// Copy authoritative terrain raster into storage-readable texture (raw bytes, no overlay blend).
pub fn sync_minimap_terrain_storage(
    images: &mut Assets<Image>,
    heat: &mut MinimapCompositeHeatTextures,
    terrain_src: &Handle<Image>,
    extent: UVec2,
) -> bool {
    ensure_heat_textures(images, heat, extent);
    let Some(src) = images.get(terrain_src) else {
        return false;
    };
    let Some(src_data) = src.data.clone() else {
        return false;
    };
    let sw = src.width();
    let sh = src.height();
    let dw = extent.x;
    let dh = extent.y;
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
        return false;
    }
    let out = if sw == dw && sh == dh {
        src_data
    } else {
        downsample_nearest_rgba(&src_data, sw, sh, dw, dh)
    };
    if out.len() != (dw * dh * 4) as usize {
        return false;
    }
    if let Some(mut dst) = images.get_mut(&heat.terrain) {
        dst.data = Some(out);
        true
    } else {
        false
    }
}

fn downsample_nearest_rgba(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    for y in 0..dh {
        for x in 0..dw {
            let sx = x * sw / dw.max(1);
            let sy = y * sh / dh.max(1);
            let si = ((sy * sw + sx) * 4) as usize;
            let di = ((y * dw + x) * 4) as usize;
            if si + 3 < src.len() && di + 3 < out.len() {
                out[di..di + 4].copy_from_slice(&src[si..si + 4]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_image_has_storage_binding_usage() {
        let img = minimap_storage_rgba_image(4, 4, "test");
        assert!(img
            .texture_descriptor
            .usage
            .contains(TextureUsages::STORAGE_BINDING));
    }

    fn test_edge_dir(id: u64, head: [f32; 3], tail: [f32; 3]) -> TransportEdgeDirectory {
        let mut dir = TransportEdgeDirectory::default();
        dir.by_edge.insert(
            TransportEdgeId(id),
            TransportEdgeMeta {
                control_points: vec![head, tail],
                ..Default::default()
            },
        );
        dir
    }

    #[test]
    fn logistics_heat_upload_maps_edge_rows() {
        let mut images = Assets::<Image>::default();
        let mut heat = MinimapCompositeHeatTextures::default();
        let mut map_views = MapViewInstances::default();
        map_views.minimap.overlays.logistics_heat = true;
        let fallback = TileWorldFallbackState {
            last_w: 64,
            last_h: 64,
            ..Default::default()
        };
        let mut dir = TransportEdgeDirectory::default();
        dir.by_edge.insert(
            TransportEdgeId(3),
            TransportEdgeMeta {
                control_points: vec![[8.0, 0.0, 4.0], [24.0, 0.0, 4.0]],
                ..Default::default()
            },
        );
        dir.by_edge.insert(
            TransportEdgeId(7),
            TransportEdgeMeta {
                control_points: vec![[12.0, 0.0, 20.0], [12.0, 0.0, 40.0]],
                ..Default::default()
            },
        );
        let logistics = LogisticsVisualSnapshot {
            active_overlay_rows: 2,
            edge_rows: vec![(3, 0.8), (7, 0.5)],
            ..Default::default()
        };
        let (ok, _, _, _, _, _, _, _, _) = upload_minimap_heat_textures(
            &mut images,
            &mut heat,
            &MinimapHeatUploadSources {
                overlay: None,
                logistics: Some(&logistics),
                construction_book: None,
                edge_directory: Some(&dir),
                ecology: None,
                operational: None,
                construction_channel: None,
                replay: None,
                veg_extract: None,
                weather_frame: None,
                map_views: &map_views,
                fallback: &fallback,
                extent: UVec2::new(32, 32),
            },
        );
        assert!(ok);
        let img = images.get(&heat.logistics).expect("logistics texture");
        let data = img.data.as_ref().expect("pixel data");
        assert!(data.iter().any(|&b| b > 0));
    }

    #[test]
    fn fire_and_logistics_toggles_are_independent() {
        let mut map_views = MapViewInstances::default();
        map_views.minimap.overlays.fire_heat = false;
        map_views.minimap.overlays.logistics_heat = true;
        let mut log_buf = vec![0u8; 32 * 32 * 4];
        let dir = test_edge_dir(5, [5.0, 0.0, 5.0], [20.0, 0.0, 5.0]);
        fill_logistics_heat_from_snapshot(
            &mut log_buf,
            32,
            32,
            Some(&LogisticsVisualSnapshot {
                edge_rows: vec![(5, 1.0)],
                ..Default::default()
            }),
            Some(&dir),
            (32, 32),
            map_views.minimap.overlays.logistics_heat,
        );
        assert!(log_buf.iter().any(|&b| b > 0));
        let fire = fire_heat_at_chunk(IVec2::ZERO, None, &map_views);
        assert_eq!(fire, 0.0);
    }

    #[test]
    fn logistics_haul_pixel_moves_and_idle_stays_at_origin() {
        let mut at_rest = vec![0u8; 16 * 16 * 4];
        let mut moved = vec![0u8; 16 * 16 * 4];
        let mut dir = TransportEdgeDirectory::default();
        dir.by_edge.insert(
            TransportEdgeId(2),
            TransportEdgeMeta {
                control_points: vec![[2.0, 0.0, 0.0], [12.0, 0.0, 0.0]],
                ..Default::default()
            },
        );
        dir.by_edge.insert(
            TransportEdgeId(5),
            TransportEdgeMeta {
                control_points: vec![[5.0, 0.0, 0.0], [5.0, 0.0, 10.0]],
                ..Default::default()
            },
        );
        let rest = LogisticsVisualSnapshot {
            edge_rows: vec![(2, 1.0), (5, 0.0)],
            haul_marker_t: vec![0.0, 0.8],
            ..Default::default()
        };
        let flowing = LogisticsVisualSnapshot {
            edge_rows: vec![(2, 1.0), (5, 0.0)],
            haul_marker_t: vec![0.8, 0.8],
            ..Default::default()
        };
        fill_logistics_heat_from_snapshot(
            &mut at_rest,
            16,
            16,
            Some(&rest),
            Some(&dir),
            (16, 16),
            true,
        );
        fill_logistics_heat_from_snapshot(
            &mut moved,
            16,
            16,
            Some(&flowing),
            Some(&dir),
            (16, 16),
            true,
        );
        let greens = |buf: &[u8]| -> Vec<(u32, u32)> {
            let mut cells = Vec::new();
            for y in 0..16u32 {
                for x in 0..16u32 {
                    if buf[((y * 16 + x) * 4 + 1) as usize] > 0 {
                        cells.push((x, y));
                    }
                }
            }
            cells
        };
        let rest_cells = greens(&at_rest);
        let moved_cells = greens(&moved);
        assert_eq!(rest_cells, vec![(2, 0), (5, 0)]);
        assert!(moved_cells.contains(&(5, 0)));
        assert!(!moved_cells.contains(&(2, 0)));
        assert_ne!(rest_cells, moved_cells);
        let idle_shift = haul_heat_pixel(5, 0.0, 0.8, &dir, (16, 16), 16, 16).expect("idle");
        assert_eq!((idle_shift.0, idle_shift.1), (5, 0));
    }

    #[test]
    fn construction_and_ecology_heat_upload_when_enabled() {
        let mut images = Assets::<Image>::default();
        let mut heat = MinimapCompositeHeatTextures::default();
        let mut map_views = MapViewInstances::default();
        map_views.minimap.overlays = crate::gui::simulation_minimap_overlay_defaults();
        map_views.minimap.overlays.construction_heat = true;
        map_views.minimap.overlays.ecology_heat = true;
        map_views.minimap.overlays.units = true;
        let fallback = TileWorldFallbackState {
            last_w: 64,
            last_h: 64,
            ..Default::default()
        };
        let mut book = CorridorConstructionBook::default();
        book.plan_edge(crate::systems::transport::TransportEdgeId(4));
        let dir = test_edge_dir(4, [16.0, 0.0, 16.0], [32.0, 0.0, 16.0]);
        let ecology = EcologyVisualSnapshot {
            ecology_chunk_count: 2,
            chunk_rows: vec![
                bevy::math::Vec4::new(1.0, 0.6, 0.2, 0.0),
                bevy::math::Vec4::new(2.0, 0.4, 0.5, 0.0),
            ],
            ..Default::default()
        };
        let mut operational = MinimapOperationalSnapshot::default();
        use crate::strategic::{LogisticsEdge, LogisticsGraph, LogisticsNode, LogisticsNodeId};
        use crate::terrain::ChunkCellKey;
        let mut graph = LogisticsGraph::default();
        graph.nodes = vec![
            LogisticsNode {
                id: LogisticsNodeId(0),
                throughput: 1.0,
                stockpile: 0.0,
                anchor: Some(ChunkCellKey::new(IVec2::new(1, 2), 0)),
            },
            LogisticsNode {
                id: LogisticsNodeId(1),
                throughput: 1.0,
                stockpile: 0.0,
                anchor: Some(ChunkCellKey::new(IVec2::new(3, 2), 0)),
            },
        ];
        graph.edges.push(LogisticsEdge {
            from: LogisticsNodeId(0),
            to: LogisticsNodeId(1),
            transport_edge: Some(crate::systems::transport::TransportEdgeId(1)),
            capacity: 1.0,
            disruption: 0.0,
            traversal_cost: 1.0,
        });
        crate::render::fill_minimap_unit_markers_from_logistics(
            Some(&graph),
            None,
            None,
            None,
            [].into_iter(),
            &mut operational.unit_markers,
        );
        let (ok, _, construction_rows, ecology_rows, _, _, unit_rows, replay_on, veg_merge) =
            upload_minimap_heat_textures(
                &mut images,
                &mut heat,
                &MinimapHeatUploadSources {
                    overlay: None,
                    logistics: None,
                    construction_book: Some(&book),
                    edge_directory: Some(&dir),
                    ecology: Some(&ecology),
                    operational: Some(&operational),
                    construction_channel: None,
                    replay: None,
                    veg_extract: None,
                    weather_frame: None,
                    map_views: &map_views,
                    fallback: &fallback,
                    extent: UVec2::new(32, 32),
                },
            );
        let _ = veg_merge;
        assert!(unit_rows > 0);
        let _ = replay_on;
        assert!(ok);
        assert!(construction_rows > 0);
        assert!(ecology_rows > 0);
        let construction = images.get(&heat.construction).expect("construction tex");
        assert!(construction.data.as_ref().is_some_and(|d| d.iter().any(|&b| b > 0)));
        let eco = images.get(&heat.ecology).expect("ecology tex");
        assert!(eco.data.as_ref().is_some_and(|d| d.iter().any(|&b| b > 0)));
    }


}
