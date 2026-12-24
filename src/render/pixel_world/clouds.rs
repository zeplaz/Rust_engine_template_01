//! PixelWorld3D cloud deck — product weather in the voxel view (CLOUD-1).
//!
//! Draws the shared [`CloudPopulation`] as soft horizontal sheets above the ground, one per lobe.
//! The deck hangs at a fixed height over the map, so clouds and the shade the sun carries for them
//! ([`crate::render::weather_vfx::cloud_shade`]) keep their places when the view zooms. The sheets
//! cast nothing into the sun's shadow maps: those only know "blocked or not" and gave every cloud
//! the same hard shadow.

use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::camera::PixelWorldCameraFrame;
use super::terrain::MeshBuf;
use super::PIXEL_WORLD_RENDER_LAYER;
use crate::render::weather_vfx::cloud_field::{CloudLobe, CloudPopulation};
use crate::render::weather_vfx::cloud_sheets::soft_puff_image;
use crate::systems::sim_control::SimDayClock;

/// Drawn thickness against real thickness: the map stays readable under a cloud.
const VIEW_DEPTH: f32 = 0.55;
/// Cloud brightness at midnight (1 = noon).
const NIGHT_LIGHT: f32 = 0.16;

#[derive(Component)]
pub struct PixelWorldCloudLayer;

#[derive(Default)]
pub(crate) struct CloudLayerState {
    material: Option<Handle<StandardMaterial>>,
    mesh: Option<Handle<Mesh>>,
    entity: Option<Entity>,
    /// What the drawn deck was built from: cloud revision, daylight, eye, focus height and view edges.
    drawn: Option<(u64, [f32; 9])>,
}

/// How strongly a sheet at `height` shows: it fades out as the eye comes down to it.
fn sheet_fade(height: f32, cam: &PixelWorldCameraFrame) -> f32 {
    let above = (cam.eye.y - height) / (cam.eye.y - cam.focus_height).max(1.0);
    let t = ((above - 0.10) / 0.30).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// One sheet per lobe, lowest first so higher clouds blend over lower ones.
pub(crate) fn build_cloud_mesh(mut lobes: Vec<CloudLobe>, cam: &PixelWorldCameraFrame, daylight: f32) -> MeshBuf {
    let mut buf = MeshBuf::default();
    lobes.sort_by(|a, b| a.height.total_cmp(&b.height));
    let light = NIGHT_LIGHT + (1.0 - NIGHT_LIGHT) * daylight.clamp(0.0, 1.0);
    for lobe in &lobes {
        let alpha = (1.0 - (-lobe.depth * VIEW_DEPTH).exp()) * sheet_fade(lobe.height, cam);
        if alpha < 0.004 {
            continue;
        }
        let at = |p: Vec2| Vec3::new(p.x, lobe.height, -p.y);
        let (c, ex, ey) = (lobe.centre, lobe.along, lobe.side);
        let shade = lobe.tint * light;
        buf.quad(
            [at(c - ex - ey), at(c + ex - ey), at(c + ex + ey), at(c - ex + ey)],
            Vec3::Y,
            [Vec2::new(0.0, 1.0), Vec2::new(1.0, 1.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 0.0)],
            [0.94 * shade, 0.96 * shade, shade, alpha],
        );
    }
    buf
}

/// Draw the cloud deck in the voxel view; hidden otherwise (top-down keeps its sprites).
#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_pixel_world_clouds(
    mut commands: Commands,
    clouds: Res<CloudPopulation>,
    cam: Res<PixelWorldCameraFrame>,
    day_clock: Option<Res<SimDayClock>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut state: Local<CloudLayerState>,
) {
    let daylight = day_clock.map_or(1.0, |c| crate::gui::tactical::sim_map_rtt::daylight_at(c.time_of_day()));
    let (eye, lo, hi) = (cam.eye, cam.ground_min, cam.ground_max);
    let from = clouds
        .shown
        .then_some((clouds.revision, [daylight, eye.x, eye.y, eye.z, cam.focus_height, lo.x, lo.y, hi.x, hi.y]));
    if from.is_some() && state.drawn == from {
        return;
    }
    state.drawn = None;
    let buf = if clouds.shown {
        // The deck is nearer the eye than the ground, so its edge of view is inside the ground's.
        build_cloud_mesh(clouds.lobes_over(cam.ground_min, cam.ground_max), &cam, daylight)
    } else {
        MeshBuf::default()
    };
    if buf.is_empty() || !crate::render::upload_layer_mesh(&mut meshes, &mut state.mesh, buf.into_mesh()) {
        if let Some(e) = state.entity {
            commands.entity(e).try_insert(Visibility::Hidden);
        }
        return;
    }
    state.drawn = from;
    let Some(mesh) = state.mesh.clone() else {
        return;
    };
    if let Some(e) = state.entity {
        commands.entity(e).try_insert((Mesh3d(mesh), Visibility::Inherited));
        return;
    }
    let material = state
        .material
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: Color::WHITE,
                base_color_texture: Some(images.add(soft_puff_image())),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                fog_enabled: false,
                ..default()
            })
        })
        .clone();
    state.entity = Some(
        commands
            .spawn((
                PixelWorldCloudLayer,
                Mesh3d(mesh),
                MeshMaterial3d(material),
                Transform::IDENTITY,
                Visibility::Inherited,
                // Rebuilt around the camera as it moves; the stored bounds would go stale.
                NoFrustumCulling,
                NotShadowCaster,
                RenderLayers::layer(PIXEL_WORLD_RENDER_LAYER),
                Pickable::IGNORE,
            ))
            .id(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::weather_vfx::cloud_field::tests::{population, sky};

    fn cam(eye_y: f32) -> PixelWorldCameraFrame {
        PixelWorldCameraFrame {
            active: true,
            eye: Vec3::new(240.0, eye_y, -200.0),
            focus: Vec2::splat(240.0),
            focus_height: 2.0,
            ground_min: Vec2::splat(60.0),
            ground_max: Vec2::splat(420.0),
            ..Default::default()
        }
    }

    fn deck(cover: f32, rain: f32, eye_y: f32, daylight: f32) -> MeshBuf {
        let c = cam(eye_y);
        build_cloud_mesh(population(sky(cover, rain)).lobes_over(c.ground_min, c.ground_max), &c, daylight)
    }

    #[test]
    fn clear_sky_draws_no_clouds() {
        assert!(deck(0.02, 0.0, 300.0, 1.0).is_empty());
    }

    #[test]
    fn clouds_differ_in_strength_and_height() {
        let buf = deck(0.9, 6.0, 300.0, 1.0);
        let alphas = buf.colors.iter().map(|c| c[3]);
        let (lo, hi) = alphas.fold((1.0f32, 0.0f32), |(l, h), a| (l.min(a), h.max(a)));
        assert!(hi > 3.0 * lo && hi < 0.75, "{lo}..{hi}");
        assert!(buf.positions.iter().any(|p| p[1] != buf.positions[0][1]));
    }

    #[test]
    fn sheets_fade_when_the_eye_is_at_the_deck() {
        assert!(!deck(0.9, 0.0, 300.0, 1.0).is_empty());
        assert!(deck(0.9, 0.0, 7.0, 1.0).is_empty());
    }

    #[test]
    fn clouds_are_dim_at_night() {
        let (day, night) = (deck(0.9, 0.0, 300.0, 1.0), deck(0.9, 0.0, 300.0, 0.0));
        assert!(night.colors[0][0] < 0.3 * day.colors[0][0]);
    }
}
