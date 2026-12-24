//! CLOUD-1 — soft cloud shade in the sun's own light.
//!
//! The sun's shadow maps only store "blocked or not", so anything they draw is one hard darkness.
//! Clouds let part of the light through. Their shade is a map of how much sun arrives, carried by
//! the voxel sun as a [`DirectionalLightTexture`]: ground, water, trees and buildings all take it
//! from the same light, on top of the crisp shadows of solid things.
//!
//! The map lies across the sun's beam, so shade falls where the sun direction puts it and
//! stretches when the sun is low.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::light::DirectionalLightTexture;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::cloud_field::{CloudLobe, CloudPopulation};
use super::cloud_sheets::puff_falloff;
use crate::render::pixel_world::PixelWorldCameraFrame;

/// Marker for the sun that carries cloud shade.
#[derive(Component)]
pub struct CloudShadedSun;

const MAP_TEXELS: usize = 160;
/// Sunlight left under the thickest cloud.
const MIN_SUN: f32 = 0.28;
/// Seconds between redraws of the map; it glides with the wind in between.
const REDRAW_SECS: f32 = 0.1;
/// Height range around the focus that must stay inside the map (display units).
const RELIEF: f32 = 60.0;

/// Placement of the map: a rectangle across the sun's beam.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShadeWindow {
    centre: Vec3,
    half: Vec2,
    rotation: Quat,
}

impl ShadeWindow {
    /// Covers the ground between `min` and `max` (tactical XY) at `height`.
    pub(crate) fn over_ground(min: Vec2, max: Vec2, height: f32, rotation: Quat) -> Self {
        let centre = (min + max) * 0.5;
        // Any turn of the view fits in a circle; sizes step so zooming does not shimmer.
        let radius = ((max - min).length() * 0.5).clamp(16.0, 700.0);
        let radius = 1.25f32.powf(radius.log(1.25).ceil());
        let up = rotation * Vec3::Y;
        let half = Vec2::new(radius, radius * Vec2::new(up.x, up.z).length() + RELIEF * up.y.abs());
        Self { centre: Vec3::new(centre.x, height, -centre.y), half, rotation }
    }

    /// World point to `-1..1` across the map (the sun's own local XY).
    fn project(&self, p: Vec3) -> Vec2 {
        (self.rotation.inverse() * (p - self.centre)).truncate() / self.half
    }

    fn turn(&self, v: Vec3) -> Vec2 {
        (self.rotation.inverse() * v).truncate() / self.half
    }

    /// Tactical XY box holding every cloud at up to `top` that can shade the map.
    fn cloud_box(&self, top: f32) -> (Vec2, Vec2) {
        let toward_sun = self.rotation * Vec3::Z;
        let rise = (top - self.centre.y).max(0.0) + RELIEF;
        let shift = toward_sun / toward_sun.y.max(0.1) * rise;
        let c = Vec2::new(self.centre.x, -self.centre.z);
        let s = Vec2::new(shift.x, -shift.z);
        let r = Vec2::splat(self.half.x);
        ((c - r).min(c + s - r), (c + r).max(c + s + r))
    }
}

/// Share of sunlight that gets through an optical depth.
pub(crate) fn sun_through(depth: f32) -> f32 {
    (-depth).exp().max(MIN_SUN)
}

/// Light map of `lobes` as the sun sees them: 255 = full sun.
pub(crate) fn draw_shade_map(lobes: &[CloudLobe], window: &ShadeWindow) -> Vec<u8> {
    let n = MAP_TEXELS;
    let mut depth = vec![0.0f32; n * n];
    // Texel (0, 0) is local (+1, -1): the light shader reads u = 0.5 - x / 2, v = 0.5 + y / 2.
    let to_texel = |p: Vec2| Vec2::new((1.0 - p.x) * 0.5, (1.0 + p.y) * 0.5) * n as f32 - 0.5;
    for lobe in lobes {
        let flat = |v: Vec2| Vec3::new(v.x, 0.0, -v.y);
        let centre = to_texel(window.project(flat(lobe.centre) + Vec3::Y * lobe.height));
        // Outline of the lobe's ellipsoid along the beam, in texels.
        let axes = [flat(lobe.along), flat(lobe.side), Vec3::Y * lobe.thickness]
            .map(|a| window.turn(a) * Vec2::new(-0.5, 0.5) * n as f32);
        let xx: f32 = axes.iter().map(|a| a.x * a.x).sum::<f32>() + 0.25;
        let yy: f32 = axes.iter().map(|a| a.y * a.y).sum::<f32>() + 0.25;
        let xy: f32 = axes.iter().map(|a| a.x * a.y).sum();
        let det = xx * yy - xy * xy;
        let reach = Vec2::new(xx.sqrt(), yy.sqrt());
        let lo = (centre - reach).ceil().max(Vec2::ZERO);
        let hi = (centre + reach).floor().min(Vec2::splat(n as f32 - 1.0));
        if lo.x > hi.x || lo.y > hi.y || det <= 0.0 {
            continue;
        }
        for y in lo.y as usize..=hi.y as usize {
            for x in lo.x as usize..=hi.x as usize {
                let d = Vec2::new(x as f32, y as f32) - centre;
                let r2 = (yy * d.x * d.x - 2.0 * xy * d.x * d.y + xx * d.y * d.y) / det;
                if r2 < 1.0 {
                    depth[y * n + x] += lobe.depth * puff_falloff(r2.max(0.0).sqrt());
                }
            }
        }
    }
    depth.into_iter().map(|d| (sun_through(d) * 255.0).round() as u8).collect()
}

fn shade_image() -> Image {
    let side = MAP_TEXELS as u32;
    let mut image = Image::new_fill(
        Extent3d { width: side, height: side, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[255],
        TextureFormat::R8Unorm,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::linear();
    image
}

#[derive(Default)]
pub(crate) struct ShadeState {
    image: Option<Handle<Image>>,
    window: Option<ShadeWindow>,
    age: f32,
    revision: u64,
}

/// Redraw the shade map and hold it across the sun's beam. The day cycle owns the sun's direction
/// and brightness; this owns its position and size, which only the map uses.
pub(crate) fn shade_sun_with_clouds(
    mut commands: Commands,
    time: Res<Time>,
    clouds: Res<CloudPopulation>,
    cam: Res<PixelWorldCameraFrame>,
    mut images: ResMut<Assets<Image>>,
    mut suns: Query<(Entity, &mut Transform, Has<DirectionalLightTexture>), With<CloudShadedSun>>,
    mut state: Local<ShadeState>,
) {
    let Ok((sun, mut transform, textured)) = suns.single_mut() else {
        return;
    };
    if !clouds.shown {
        if textured {
            commands.entity(sun).remove::<DirectionalLightTexture>();
        }
        state.window = None;
        return;
    }
    state.age += time.delta_secs();
    if state.window.is_none() || (state.age >= REDRAW_SECS && state.revision != clouds.revision) || state.outgrown(&cam) {
        let window = ShadeWindow::over_ground(cam.ground_min, cam.ground_max, cam.focus_height, transform.rotation);
        let (lo, hi) = window.cloud_box(clouds.top_height());
        let map = draw_shade_map(&clouds.lobes_over(lo, hi), &window);
        let handle = state.image.get_or_insert_with(|| images.add(shade_image())).clone();
        if let Some(mut image) = images.get_mut(&handle) {
            image.data = Some(map);
        }
        state.window = Some(window);
        state.age = 0.0;
        state.revision = clouds.revision;
    }
    let (Some(window), Some(image)) = (state.window, state.image.clone()) else {
        return;
    };
    let glide = clouds.mean_drift * state.age;
    transform.translation = window.centre + Vec3::new(glide.x, 0.0, -glide.y);
    transform.scale = window.half.extend(1.0);
    if !textured {
        commands.entity(sun).insert(DirectionalLightTexture { image, tiled: true });
    }
}

impl ShadeState {
    /// The view has moved or zoomed off the drawn map.
    fn outgrown(&self, cam: &PixelWorldCameraFrame) -> bool {
        self.window.is_some_and(|w| {
            let centre = (cam.ground_min + cam.ground_max) * 0.5;
            let radius = (cam.ground_max - cam.ground_min).length() * 0.5;
            centre.distance(Vec2::new(w.centre.x, -w.centre.z)) + radius > w.half.x * 1.05
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lobe(centre: Vec2, depth: f32) -> CloudLobe {
        CloudLobe { centre, height: 30.0, along: Vec2::X * 12.0, side: Vec2::Y * 6.0, thickness: 2.0, depth, tint: 1.0 }
    }

    fn sun(elevation_deg: f32) -> Quat {
        Quat::from_euler(EulerRot::YXZ, 0.6, (-elevation_deg).to_radians(), 0.0)
    }

    fn window(elevation_deg: f32) -> ShadeWindow {
        ShadeWindow::over_ground(Vec2::new(-50.0, -40.0), Vec2::new(50.0, 40.0), 0.0, sun(elevation_deg))
    }

    /// Sunlight at a ground point, read the way the light shader reads the map.
    fn light_at(map: &[u8], w: &ShadeWindow, p: Vec2) -> u8 {
        let l = w.project(Vec3::new(p.x, 0.0, -p.y));
        let uv = Vec2::new(l.x * -0.5 + 0.5, l.y * 0.5 + 0.5);
        let t = (uv * MAP_TEXELS as f32).floor().as_uvec2();
        map[t.y as usize * MAP_TEXELS + t.x as usize]
    }

    fn shadow_point(cloud: Vec2, height: f32, rotation: Quat) -> Vec2 {
        let beam = rotation * Vec3::NEG_Z;
        let hit = Vec3::new(cloud.x, height, -cloud.y) + beam * (height / -beam.y);
        Vec2::new(hit.x, -hit.z)
    }

    #[test]
    fn shade_falls_where_the_sun_puts_it() {
        for elevation in [70.0, 40.0] {
            let w = window(elevation);
            let map = draw_shade_map(&[lobe(Vec2::new(8.0, 5.0), 1.0)], &w);
            let at = shadow_point(Vec2::new(8.0, 5.0), 30.0, sun(elevation));
            assert!(light_at(&map, &w, at) < 110, "{elevation}: {}", light_at(&map, &w, at));
            assert_eq!(light_at(&map, &w, at + Vec2::new(-30.0, 0.0)), 255, "{elevation}");
        }
    }

    #[test]
    fn thicker_clouds_shade_darker_and_edges_are_soft() {
        let w = window(60.0);
        let darkest = |d| *draw_shade_map(&[lobe(Vec2::ZERO, d)], &w).iter().min().unwrap();
        let (thin, thick, storm) = (darkest(0.1), darkest(0.7), darkest(4.0));
        assert!(thin > thick && thick > storm);
        assert_eq!(storm, (MIN_SUN * 255.0).round() as u8);
        let map = draw_shade_map(&[lobe(Vec2::ZERO, 0.7)], &w);
        let mut levels: Vec<u8> = map.clone();
        levels.sort_unstable();
        levels.dedup();
        assert!(levels.len() > 20, "a gradient, not one darkness: {}", levels.len());
    }

    #[test]
    fn no_clouds_is_full_sun() {
        assert!(draw_shade_map(&[], &window(45.0)).iter().all(|&v| v == 255));
    }

    #[test]
    fn the_map_covers_the_ground_in_view() {
        for elevation in [70.0, 20.0] {
            let w = window(elevation);
            for p in [Vec2::new(-50.0, -40.0), Vec2::new(50.0, -40.0), Vec2::new(50.0, 40.0), Vec2::new(-50.0, 40.0)] {
                let l = w.project(Vec3::new(p.x, 0.0, -p.y));
                assert!(l.abs().max_element() <= 1.0, "{elevation} {p}: {l}");
            }
        }
    }
}
