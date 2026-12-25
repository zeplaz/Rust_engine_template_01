//! Hand-drawn water: two Studio materials packed into one texture that both water views move with
//! the current (`ink_at` in the shared flow look of `water_field.wgsl` / `water_field_3d.wesl`).
//!
//! RGB holds the strokes as change around 0.5, A holds the foam swatch's pale gaps. A missing or
//! unreadable swatch leaves its channels neutral, which draws the plain procedural water.

use std::path::Path;

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use image::{imageops, RgbImage};
use serde::Deserialize;

use super::pixel_world::equipment_kits::finish_albedo;

const CONFIG: &str = "assets/configs/water/water_ink_v1.ron";
/// Side of the packed texture (the shaders' `INK_PX`).
const INK_PX: u32 = 256;
/// Spread of the strokes after levelling, so a faint and a bold swatch move the water alike.
const STROKE_SPREAD: f32 = 0.16;

#[derive(Deserialize)]
struct WaterInkFile {
    strokes: String,
    foam: String,
}

/// The packed texture (sole writer: [`load_water_ink`]).
#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(bevy::render::RenderApp)]
pub(crate) struct WaterInk {
    pub image: Handle<Image>,
}

pub(crate) struct WaterInkPlugin;

impl Plugin for WaterInkPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WaterInk>()
            .add_plugins(ExtractResourcePlugin::<WaterInk>::default())
            .add_systems(Startup, load_water_ink);
    }
}

fn load_water_ink(mut images: ResMut<Assets<Image>>, mut ink: ResMut<WaterInk>) {
    let (strokes, foam) = match read_config(Path::new(CONFIG)) {
        Ok(file) => (swatch(&file.strokes), swatch(&file.foam)),
        Err(e) => {
            warn!("{CONFIG}: {e}, drawing plain water");
            (None, None)
        }
    };
    ink.image = images.add(ink_image(pack(strokes.as_ref(), foam.as_ref())));
}

fn read_config(path: &Path) -> Result<WaterInkFile, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    ron::from_str(&text).map_err(|e| e.to_string())
}

fn swatch(id: &str) -> Option<RgbImage> {
    let picture = finish_albedo(id)
        .ok_or_else(|| "not a material ID".to_owned())
        .and_then(|path| image::open(path).map_err(|e| e.to_string()));
    match picture {
        Ok(p) => Some(p.resize_exact(INK_PX, INK_PX, imageops::FilterType::Triangle).to_rgb8()),
        Err(e) => {
            warn!("water swatch {id}: {e}");
            None
        }
    }
}

fn luma(p: &image::Rgb<u8>) -> f32 {
    (0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])) / 255.0
}

fn code(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Strokes as change around 0, every row and column averaging 0. Where marker passes overlap a swatch
/// has dark lines right across it; repeated over a lake those joined up into ruled paper.
fn level_strokes(s: &RgbImage) -> Vec<[f32; 3]> {
    let side = INK_PX as usize;
    let mut px: Vec<[f32; 3]> = s.pixels().map(|p| p.0.map(|v| f32::from(v) / 255.0)).collect();
    for (along, across) in [(1, side), (side, 1)] {
        for line in 0..side {
            for c in 0..3 {
                let at = |i: usize| line * across + i * along;
                let mean = (0..side).map(|i| px[at(i)][c]).sum::<f32>() / side as f32;
                (0..side).for_each(|i| px[at(i)][c] -= mean);
            }
        }
    }
    let light = |p: &[f32; 3]| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
    let spread = (px.iter().map(|p| light(p).powi(2)).sum::<f32>() / px.len() as f32).sqrt();
    let gain = STROKE_SPREAD / spread.max(0.01);
    px.iter().map(|p| p.map(|v| v * gain)).collect()
}

/// Top level, RGBA, row by row.
fn pack(strokes: Option<&RgbImage>, foam: Option<&RgbImage>) -> Vec<u8> {
    let mut out = [128u8, 128, 128, 0].repeat((INK_PX * INK_PX) as usize);
    let n = (INK_PX * INK_PX) as f32;
    if let Some(s) = strokes {
        for (o, p) in out.chunks_exact_mut(4).zip(level_strokes(s)) {
            for c in 0..3 {
                o[c] = code(0.5 + p[c]);
            }
        }
    }
    if let Some(f) = foam {
        // Stretch between the 5th and 98th percentile: ink 0, paper 1.
        let mut sorted: Vec<f32> = f.pixels().map(luma).collect();
        sorted.sort_by(f32::total_cmp);
        let at = |q: f32| sorted[((n - 1.0) * q) as usize];
        let (lo, hi) = (at(0.05), at(0.98));
        for (o, p) in out.chunks_exact_mut(4).zip(f.pixels()) {
            o[3] = code((luma(p) - lo) / (hi - lo).max(0.01));
        }
    }
    out
}

/// Repeating texture with a full mip chain, so zoomed-out water calms down instead of sparkling.
fn ink_image(top: Vec<u8>) -> Image {
    let (mut data, mut level, mut side) = (top.clone(), top, INK_PX as usize);
    while side > 1 {
        let half = side / 2;
        level = (0..half * half * 4)
            .map(|i| {
                let (x, y, c) = (i / 4 % half * 2, i / 4 / half * 2, i % 4);
                let at = |dx: usize, dy: usize| u32::from(level[((y + dy) * side + x + dx) * 4 + c]);
                ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8
            })
            .collect();
        data.extend_from_slice(&level);
        side = half;
    }
    let size = Extent3d { width: INK_PX, height: INK_PX, depth_or_array_layers: 1 };
    let mut image = Image::new_uninit(
        size,
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = INK_PX.ilog2() + 1;
    image.data = Some(data);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_config_names_readable_swatches() {
        let file = read_config(Path::new(CONFIG)).expect("config");
        let (strokes, foam) = (swatch(&file.strokes).expect("strokes"), swatch(&file.foam).expect("foam"));
        let px = pack(Some(&strokes), Some(&foam));
        let n = px.len() / 4;
        // Strokes neither brighten nor darken the water as a whole.
        for c in 0..3 {
            let mean = px.iter().skip(c).step_by(4).map(|v| f32::from(*v)).sum::<f32>() / n as f32;
            assert!((mean - 127.5).abs() < 6.0, "channel {c} mean {mean}");
        }
        // No line runs right across: tiled over still water it would read as ruled paper.
        let side = INK_PX as usize;
        for i in 0..side {
            let row = (0..side).map(|x| f32::from(px[(i * side + x) * 4 + 1])).sum::<f32>() / side as f32;
            let column = (0..side).map(|y| f32::from(px[(y * side + i) * 4 + 1])).sum::<f32>() / side as f32;
            assert!((row - 127.5).abs() < 6.0 && (column - 127.5).abs() < 6.0, "line {i}: {row} {column}");
        }
        // The foam swatch has both ink and paper.
        let paper = px.iter().skip(3).step_by(4).filter(|v| **v > 170).count() as f32 / n as f32;
        assert!((0.03..0.6).contains(&paper), "paper share {paper}");
    }

    #[test]
    fn a_missing_swatch_is_neutral_and_every_mip_is_present() {
        assert!(swatch("no_such_material").is_none() && swatch("../escape").is_none());
        let image = ink_image(pack(None, None));
        let texels: u32 = (0..=INK_PX.ilog2()).map(|m| (INK_PX >> m).pow(2)).sum();
        let data = image.data.expect("data");
        assert_eq!(data.len() as u32, texels * 4);
        assert_eq!(data[data.len() - 4..], [128, 128, 128, 0]);
    }

    /// The shaders and this file agree on the texture's side.
    #[test]
    fn shaders_use_this_texture_size() {
        for path in ["assets/shaders/water/water_field.wgsl", "assets/shaders/water/water_field_3d.wesl"] {
            let src = std::fs::read_to_string(path).expect(path);
            assert!(src.contains(&format!("const INK_PX: f32 = {INK_PX}.0;")), "{path}");
        }
    }
}
