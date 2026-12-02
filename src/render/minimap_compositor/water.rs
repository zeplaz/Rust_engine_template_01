//! Live water for the minimap: the voxel field's water surface (reservoir, flood, rivers) painted
//! into a small texture the compositor blends over the land. The world bake and the CPU raster
//! both draw a water cell's *bed*, so without this the minimap never shows impounded or flood water.

use bevy::prelude::*;
use bevy::render::extract_resource::ExtractResource;
use bevy::render::RenderApp;

use super::composite::minimap_storage_rgba_image;
use super::render_target::MinimapRenderTargetRegistry;
use crate::render::pixel_world::PixelWorldTerrainField;

/// Depth (m) painted as the deepest water colour.
const DEEP_M: f32 = 12.0;
/// Repaint at most this often (seconds) while the water moves.
const PAINT_EVERY_S: f32 = 0.5;

/// Water layer texture (RGBA8, minimap RT size): `a` = 255 wet, `r` = depth / [`DEEP_M`].
/// Rows run like the land texture (row 0 = tile row 0).
#[derive(Resource, Debug, Default, Clone, ExtractResource)]
#[extract_app(RenderApp)]
pub struct MinimapWaterTexture {
    pub image: Handle<Image>,
    pub extent: UVec2,
    /// Bumps on every repaint (compositor fingerprint).
    pub revision: u64,
    src_revision: u64,
}

/// Paint `width x height` field water into `dw x dh` RGBA: each texel takes the deepest cell it
/// covers, so a narrow river survives the downsample.
#[must_use]
pub fn paint_water_rgba(width: u32, height: u32, water: &[f32], ground: &[f32], units_per_metre: f32, dw: u32, dh: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    if width == 0 || height == 0 || water.len() < (width * height) as usize || ground.len() < water.len() {
        return out;
    }
    let upm = units_per_metre.max(1e-6);
    for ty in 0..dh {
        let y0 = (ty * height / dh).min(height - 1);
        let y1 = (((ty + 1) * height).div_ceil(dh)).clamp(y0 + 1, height);
        for tx in 0..dw {
            let x0 = (tx * width / dw).min(width - 1);
            let x1 = (((tx + 1) * width).div_ceil(dw)).clamp(x0 + 1, width);
            let mut deepest = f32::NEG_INFINITY;
            for y in y0..y1 {
                let row = (y * width) as usize;
                for x in x0..x1 {
                    let i = row + x as usize;
                    let w = water[i];
                    if w.is_finite() {
                        deepest = deepest.max((w - ground[i]) / upm);
                    }
                }
            }
            if deepest.is_finite() {
                let o = ((ty * dw + tx) * 4) as usize;
                out[o] = ((deepest / DEEP_M).clamp(0.0, 1.0) * 255.0) as u8;
                out[o + 3] = 255;
            }
        }
    }
    out
}

/// Repaint the water layer when the field's water changed (throttled) or the RT resized.
pub fn paint_minimap_water_system(
    time: Res<Time>,
    field: Option<Res<PixelWorldTerrainField>>,
    registry: Res<MinimapRenderTargetRegistry>,
    mut tex: ResMut<MinimapWaterTexture>,
    mut images: ResMut<Assets<Image>>,
    mut since: Local<f32>,
) {
    *since += time.delta_secs();
    let Some(field) = field.filter(|f| f.is_ready() && f.water.len() == f.ground.len()) else {
        return;
    };
    let extent = registry.committed_size.max(UVec2::splat(1));
    let resized = tex.extent != extent || images.get(&tex.image).is_none();
    if !resized && (tex.src_revision == field.water_revision || *since < PAINT_EVERY_S) {
        return;
    }
    *since = 0.0;
    if resized {
        tex.image = images.add(minimap_storage_rgba_image(extent.x, extent.y, "minimap_water"));
        tex.extent = extent;
    }
    let data = paint_water_rgba(field.width, field.height, &field.water, &field.ground, field.units_per_metre, extent.x, extent.y);
    if let Some(mut img) = images.get_mut(&tex.image) {
        img.data = Some(data);
    }
    tex.src_revision = field.water_revision;
    tex.revision = tex.revision.wrapping_add(1);
}

#[cfg(test)]
mod tests {
    use super::paint_water_rgba;

    #[test]
    fn narrow_river_survives_downsample_and_dry_stays_clear() {
        // 8x2 field, one wet column (x=3) 4 m deep; painted into 2x1.
        let w = 8;
        let water: Vec<f32> = (0..16).map(|i| if i % 8 == 3 { 4.0 } else { f32::NEG_INFINITY }).collect();
        let ground = vec![0.0; 16];
        let px = paint_water_rgba(w, 2, &water, &ground, 1.0, 2, 1);
        assert_eq!(px[3], 255, "texel covering x 0..4 is wet");
        assert!(px[0] > 0, "depth encoded");
        assert_eq!(px[7], 0, "texel covering x 4..8 is dry");
    }
}
