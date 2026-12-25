//! Companion to the Studio colour atlas. Green is perceptual roughness and blue is metallic.
//! A missing profile preserves the original matte site material, including signs and slot zero.
use super::{imageops, RgbaImage, Value};
use crate::render::pixel_world::equipment_kits::finish_albedo;
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use image::Rgba;

/// Bevy forward StandardMaterial maps, with exactly the colour atlas UVs.
#[derive(Default)]
pub(in crate::render::pixel_world) struct FinishMaps {
    orm: Option<Handle<Image>>,
    specular: Option<Handle<Image>>,
    coat: Option<Handle<Image>>,
    normal: Option<Handle<Image>>,
    grain: Option<Handle<Image>>,
}

impl FinishMaps {
    pub(in crate::render::pixel_world) fn bind(&self, mat: &mut StandardMaterial) {
        mat.metallic_roughness_texture = self.orm.clone();
        mat.occlusion_texture = self.orm.clone();
        mat.specular_tint_texture = self.specular.clone();
        mat.clearcoat_texture = self.coat.clone();
        mat.clearcoat_roughness_texture = self.coat.clone();
        mat.normal_map_texture = self.normal.clone();
        mat.anisotropy_texture = self.grain.clone();
        mat.perceptual_roughness = if self.orm.is_some() { 1.0 } else { 0.8 };
        mat.metallic = if self.orm.is_some() { 1.0 } else { 0.0 };
        mat.reflectance = if self.specular.is_some() { 1.0 } else { 0.15 };
        mat.clearcoat = if self.coat.is_some() { 1.0 } else { 0.0 };
        mat.clearcoat_perceptual_roughness = 1.0;
        mat.anisotropy_strength = if self.grain.is_some() { 1.0 } else { 0.0 };
    }
}

pub(super) struct Atlas {
    orm: RgbaImage,
    specular: RgbaImage,
    coat: Option<RgbaImage>,
    normal: Option<RgbaImage>,
    grain: Option<RgbaImage>,
}

impl Atlas {
    pub(super) fn new(side: u32) -> Self {
        Self {
            orm: RgbaImage::from_pixel(side, side, DEFAULT),
            specular: RgbaImage::from_pixel(side, side, Rgba([38, 38, 38, 255])),
            coat: None,
            normal: None,
            grain: None,
        }
    }

    pub(super) fn upload(self, images: &mut Assets<Image>) -> FinishMaps {
        let mut add = |data: RgbaImage| {
            images.add(Image::new(
                Extent3d {
                    width: data.width(),
                    height: data.height(),
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                data.into_raw(),
                TextureFormat::Rgba8Unorm,
                RenderAssetUsages::default(),
            ))
        };
        FinishMaps {
            orm: Some(add(self.orm)),
            specular: Some(add(self.specular)),
            coat: self.coat.map(&mut add),
            normal: self.normal.map(&mut add),
            grain: self.grain.map(add),
        }
    }
}

pub(super) const DEFAULT: Rgba<u8> = Rgba([255, 204, 0, 255]);

pub(crate) fn profiles() -> Value {
    let path = "assets/materials/profiles/material_profiles_v1.json";
    match std::fs::read(path)
        .ok()
        .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
    {
        Some(mut registry) if registry["profiles"].is_object() => registry["profiles"].take(),
        _ => {
            bevy::log::warn!("Cannot read {path}, using matte Studio finishes");
            Value::Null
        }
    }
}

fn channel(value: &Value, fallback: u8) -> u8 {
    value
        .as_f64()
        .map_or(fallback, |v| (v.clamp(0., 1.) * 255.).round() as u8)
}

pub(super) fn write_slot(atlas: &mut Atlas, x: u32, y: u32, id: &str, profiles: &Value) {
    let Some(path) = finish_albedo(id) else {
        return;
    };
    let Some(row) = profiles.get(id).filter(|r| r.is_object()) else {
        return;
    };
    let metal = channel(&row["metallic"], DEFAULT[2]);
    let rough = channel(&row["roughness_base"], DEFAULT[1]);
    let map = image::open(path.with_file_name("roughness.png"))
        .ok()
        .map(|img| {
            img.resize_exact(128, 128, imageops::FilterType::Triangle)
                .to_luma8()
        });
    let side = atlas.orm.width();
    let spec = channel(&row["specular"], 38);
    // Tint components are linear, so Bevy can multiply the combined RGB by unit reflectance.
    let tint = [0, 1, 2].map(|i| {
        ((u16::from(channel(&row["specular_tint"][i], 255)) * u16::from(spec) + 127) / 255) as u8
    });
    let coat = channel(&row["clearcoat"], 0);
    let polish = channel(&row["coat_roughness"], 64);
    let ao = 255 - channel(&row["occlusion"], 0);
    let grain = channel(&row["anisotropy"], 0);
    let angle = row["grain_angle"]
        .as_f64()
        .unwrap_or(0.)
        .clamp(0., 360.)
        .to_radians();
    let direction = [angle.cos(), angle.sin()].map(|v| ((v + 1.) * 127.5).round() as u8);
    let strength = f32::from(channel(&row["normal_strength"], 0)) / 255.;
    let normals = (strength > 0.)
        .then(|| image::open(path.with_file_name("normal.png")).ok())
        .flatten()
        .map(|img| {
            img.resize_exact(128, 128, imageops::FilterType::Triangle)
                .to_rgb8()
        });
    if coat > 0 {
        atlas
            .coat
            .get_or_insert_with(|| RgbaImage::from_pixel(side, side, Rgba([0, 64, 0, 255])));
    }
    if grain > 0 {
        atlas
            .grain
            .get_or_insert_with(|| RgbaImage::from_pixel(side, side, Rgba([255, 128, 0, 255])));
    }
    if normals.is_some() {
        atlas
            .normal
            .get_or_insert_with(|| RgbaImage::from_pixel(side, side, Rgba([128, 128, 255, 255])));
    }
    for v in 0..128 {
        for u in 0..128 {
            let green = map.as_ref().map_or(rough, |m| m.get_pixel(u, v)[0]);
            let (a, b) = (x + u, y + v);
            atlas.orm.put_pixel(a, b, Rgba([ao, green, metal, 255]));
            atlas
                .specular
                .put_pixel(a, b, Rgba([tint[0], tint[1], tint[2], 255]));
            if let Some(tex) = &mut atlas.coat {
                tex.put_pixel(a, b, Rgba([coat, polish, 0, 255]));
            }
            if let Some(tex) = &mut atlas.grain {
                tex.put_pixel(a, b, Rgba([direction[0], direction[1], grain, 255]));
            }
            if let (Some(map), Some(tex)) = (&normals, &mut atlas.normal) {
                let n = map.get_pixel(u, v);
                let tilt = |c: u8| 128. + (f32::from(c) - 128.) * strength;
                tex.put_pixel(
                    a,
                    b,
                    Rgba([
                        tilt(n[0]).round() as u8,
                        tilt(n[1]).round() as u8,
                        (255. - (255. - f32::from(n[2])) * strength).round() as u8,
                        255,
                    ]),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn quality_fuzz_finish_response() {
        let mut atlas = Atlas::new(256);
        for v in -32..=288 {
            let row = json!({"metallic": v as f64 / 255.0, "roughness_base": "bad"});
            assert_eq!(channel(&row["metallic"], 0), v.clamp(0, 255) as u8);
            assert_eq!(channel(&row["roughness_base"], 204), 204);
        }
        let data = json!({"test_missing_map": {"metallic": 0.5, "roughness_base": 0.2},
                          "../escape": {"metallic": 1.0}});
        write_slot(&mut atlas, 0, 0, "../escape", &data);
        write_slot(&mut atlas, 128, 0, "test_missing_map", &data);
        for (x, _, pixel) in atlas.orm.enumerate_pixels().filter(|(_, y, _)| *y < 128) {
            assert_eq!(
                *pixel,
                if x < 128 {
                    DEFAULT
                } else {
                    Rgba([255, 51, 128, 255])
                }
            );
        }
        let mut rows = profiles();
        rows["texture_024_01"]["metallic"] = json!(0.75);
        let row = &mut rows["texture_024_01"];
        row["specular"] = json!(0.8);
        row["specular_tint"] = json!([1.0, 0.5, 0.0]);
        row["clearcoat"] = json!(0.6);
        row["coat_roughness"] = json!(0.4);
        row["normal_strength"] = json!(1.0);
        row["anisotropy"] = json!(0.2);
        row["grain_angle"] = json!(90);
        row["occlusion"] = json!(0.2);
        write_slot(&mut atlas, 128, 0, "texture_024_01", &rows);
        assert_eq!(atlas.specular.get_pixel(128, 0).0, [204, 102, 0, 255]);
        assert_eq!(
            atlas.coat.as_ref().unwrap().get_pixel(128, 0).0,
            [153, 102, 0, 255]
        );
        assert_eq!(
            atlas.grain.as_ref().unwrap().get_pixel(128, 0).0,
            [128, 255, 51, 255]
        );
        assert_eq!(atlas.orm.get_pixel(128, 0)[0], 204);
        assert!(atlas.normal.is_some());
        assert_eq!(atlas.orm.get_pixel(128, 0)[2], 191);
        assert!(atlas
            .orm
            .pixels()
            .skip(128)
            .take(128)
            .any(|p| p[1] != atlas.orm.get_pixel(128, 0)[1]));
        let mut mat = StandardMaterial::default();
        atlas.upload(&mut Assets::default()).bind(&mut mat);
        assert_eq!(mat.reflectance, 1.);
        assert_eq!(mat.anisotropy_strength, 1.);
        assert!(mat.specular_tint_texture.is_some() && mat.normal_map_texture.is_some());
        assert_eq!(mat.clearcoat_texture, mat.clearcoat_roughness_texture);
        FinishMaps::default().bind(&mut mat);
        assert_eq!(mat.reflectance, 0.15);
        assert!(mat.clearcoat_texture.is_none());
    }
}
