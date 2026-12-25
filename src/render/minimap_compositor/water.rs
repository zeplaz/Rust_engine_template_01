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
    /// Field `(revision, water_revision)` last painted.
    painted: (u64, u64),
}

/// Is wet cell `(x, y)` in water fewer than `span` cells across, along x or along y? Such water
/// can fill less than half of every block it touches.
fn in_narrow_water(water: &[f32], width: u32, height: u32, x: u32, y: u32, span: UVec2) -> bool {
    let wet = |x: u32, y: u32| water[(y * width + x) as usize].is_finite();
    let along_x = 1
        + (x + 1..width).take(span.x as usize).take_while(|&n| wet(n, y)).count()
        + (0..x).rev().take(span.x as usize).take_while(|&n| wet(n, y)).count();
    let along_y = 1
        + (y + 1..height).take(span.y as usize).take_while(|&n| wet(x, n)).count()
        + (0..y).rev().take(span.y as usize).take_while(|&n| wet(x, n)).count();
    along_x < span.x as usize || along_y < span.y as usize
}

/// Paint `width x height` field water into `dw x dh` RGBA. A texel is wet when at least half of
/// the cells it covers are wet, or when it holds water too narrow to fill half a block (so a
/// thin river survives the downsample). Its depth is the deepest of those cells, measured from
/// the exact ground: the terraced column can stand above the true water level.
#[must_use]
pub fn paint_water_rgba(width: u32, height: u32, water: &[f32], ground_exact: &[f32], units_per_metre: f32, dw: u32, dh: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    if width == 0 || height == 0 || water.len() < (width * height) as usize || ground_exact.len() < water.len() {
        return out;
    }
    let upm = units_per_metre.max(1e-6);
    let span = UVec2::new(width.div_ceil(dw.max(1)), height.div_ceil(dh.max(1)));
    for ty in 0..dh {
        let y0 = (ty * height / dh).min(height - 1);
        let y1 = (((ty + 1) * height).div_ceil(dh)).clamp(y0 + 1, height);
        for tx in 0..dw {
            let x0 = (tx * width / dw).min(width - 1);
            let x1 = (((tx + 1) * width).div_ceil(dw)).clamp(x0 + 1, width);
            let mut deepest = 0.0_f32;
            let mut wet = 0;
            for y in y0..y1 {
                let row = (y * width) as usize;
                for x in x0..x1 {
                    let i = row + x as usize;
                    let w = water[i];
                    if w.is_finite() {
                        wet += 1;
                        deepest = deepest.max((w - ground_exact[i]) / upm);
                    }
                }
            }
            let painted = wet > 0
                && (wet * 2 >= (x1 - x0) * (y1 - y0)
                    || (y0..y1).any(|y| {
                        (x0..x1).any(|x| {
                            water[(y * width + x) as usize].is_finite() && in_narrow_water(water, width, height, x, y, span)
                        })
                    }));
            if painted {
                let o = ((ty * dw + tx) * 4) as usize;
                // Rounded up, so the shallowest wet depth still reads as wet.
                out[o] = ((deepest / DEEP_M).clamp(0.0, 1.0) * 255.0).ceil() as u8;
                out[o + 3] = 255;
            }
        }
    }
    out
}

/// Repaint the water layer when the field was rebuilt or patched (throttled) or the RT resized.
/// A rebuild (new world, loaded save) replaces the water and bumps only `revision`.
pub fn paint_minimap_water_system(
    time: Res<Time>,
    field: Option<Res<PixelWorldTerrainField>>,
    registry: Res<MinimapRenderTargetRegistry>,
    mut tex: ResMut<MinimapWaterTexture>,
    mut images: ResMut<Assets<Image>>,
    mut since: Local<f32>,
) {
    *since += time.delta_secs();
    let Some(field) = field.filter(|f| f.is_ready() && f.water.len() == f.ground_exact.len()) else {
        return;
    };
    let extent = registry.committed_size.max(UVec2::splat(1));
    let resized = tex.extent != extent || images.get(&tex.image).is_none();
    let source = (field.revision, field.water_revision);
    if !resized && (tex.painted == source || *since < PAINT_EVERY_S) {
        return;
    }
    *since = 0.0;
    if resized {
        tex.image = images.add(minimap_storage_rgba_image(extent.x, extent.y, "minimap_water"));
        tex.extent = extent;
    }
    let data = paint_water_rgba(field.width, field.height, &field.water, &field.ground_exact, field.units_per_metre, extent.x, extent.y);
    if let Some(mut img) = images.get_mut(&tex.image) {
        img.data = Some(data);
    }
    tex.painted = source;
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

    #[test]
    fn a_wide_river_does_not_spill_onto_its_banks() {
        // 16x4 field, river on x 3..13; 4x1 texels of 4x4 cells.
        let water: Vec<f32> = (0..64).map(|i| if (3..13).contains(&(i % 16)) { 4.0 } else { f32::NEG_INFINITY }).collect();
        let px = paint_water_rgba(16, 4, &water, &[0.0; 64], 1.0, 4, 1);
        let wet: Vec<bool> = px.chunks(4).map(|t| t[3] == 255).collect();
        assert_eq!(wet, [false, true, true, false], "end texels are one quarter wet");
    }

    #[test]
    fn the_shallowest_wet_cell_reads_back_as_wet() {
        let px = paint_water_rgba(1, 1, &[0.3], &[0.0], 1.0, 1, 1);
        assert!(f32::from(px[0]) / 255.0 * super::DEEP_M >= 0.3);
    }

    #[test]
    fn depth_is_measured_from_the_exact_ground_not_the_terrace() {
        use bevy::ecs::system::RunSystemOnce;
        use bevy::prelude::*;

        // True ground 0, terraced column 8 m: 5 m of water draws as a film on top of the column.
        let mut field = crate::render::pixel_world::PixelWorldTerrainField::default();
        (field.width, field.height, field.units_per_metre) = (1, 1, 1.0);
        field.ground = vec![8.0];
        field.ground_exact = vec![0.0];
        field.water = vec![8.3];
        let mut world = World::new();
        world.insert_resource(field);
        world.init_resource::<Time>();
        world.init_resource::<super::MinimapRenderTargetRegistry>();
        world.init_resource::<super::MinimapWaterTexture>();
        world.init_resource::<Assets<Image>>();
        world.run_system_once(super::paint_minimap_water_system).expect("paint");
        let handle = world.resource::<super::MinimapWaterTexture>().image.clone();
        let image = world.resource::<Assets<Image>>().get(&handle).expect("image");
        let depth_m = f32::from(image.data.as_ref().expect("data")[0]) / 255.0 * super::DEEP_M;
        assert!(depth_m > 8.0, "8.3 m over the exact ground, got {depth_m}");
    }

    #[test]
    fn a_rebuilt_field_repaints_without_a_water_patch() {
        use bevy::prelude::*;

        let mut field = crate::render::pixel_world::PixelWorldTerrainField::default();
        (field.width, field.height, field.units_per_metre) = (1, 1, 1.0);
        field.ground = vec![0.0];
        field.ground_exact = vec![0.0];
        field.water = vec![4.0];
        let mut world = World::new();
        world.insert_resource(field);
        world.init_resource::<Time>();
        world.init_resource::<super::MinimapRenderTargetRegistry>();
        world.init_resource::<super::MinimapWaterTexture>();
        world.init_resource::<Assets<Image>>();
        let mut schedule = Schedule::default();
        schedule.add_systems(super::paint_minimap_water_system);
        schedule.run(&mut world);

        // What a rebuild for a dry new world leaves: new water, only `revision` bumped.
        let mut field = world.resource_mut::<crate::render::pixel_world::PixelWorldTerrainField>();
        field.water = vec![f32::NEG_INFINITY];
        field.revision += 1;
        world.resource_mut::<Time>().advance_by(std::time::Duration::from_secs(1));
        schedule.run(&mut world);

        let handle = world.resource::<super::MinimapWaterTexture>().image.clone();
        let image = world.resource::<Assets<Image>>().get(&handle).expect("image");
        assert_eq!(image.data.as_ref().expect("data")[3], 0, "old water is gone");
    }
}
