//! PixelWorld3D fire VFX — flames, embers and smoke in the voxel view.
//!
//! The top-down view draws fire particles with a Core2d pass (`gpu_fire_particle_raster`) that
//! only runs on the 2D `TileDebugRenderHost` camera. In the voxel view that camera is inactive and
//! the [`super::PixelWorldCamera`] (Camera3d) only draws [`super::PIXEL_WORLD_RENDER_LAYER`], so the
//! fire rows were animated every frame but never drawn — the only sign of fire was the ground
//! tint blinking. Same situation and same fix shape as [`super::rain`].
//!
//! **Read only.** Rows come from [`WorldFireParticleFrame`] (sole writer: the fire VFX pack).
//! Each animated row carries its ground position and height lift
//! ([`particle_ground_and_height_m`]); this layer stands it on the voxel surface and billboards
//! it toward the camera. Flames / embers / sparks draw additive; smoke draws as soft puffs lit by
//! the sun, so it darkens at night.

use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::camera::PixelWorldCameraFrame;
use super::field::PixelWorldTerrainField;
use super::terrain::MeshBuf;
use super::{tile_to_world3, PIXEL_WORLD_RENDER_LAYER};
use crate::gui::WorldPresentationMode;
use crate::render::fire_vfx::particle_anim::particle_ground_and_height_m;
use crate::render::fire_vfx::{GpuParticleInstance, WorldFireParticleFrame};
use crate::render::fire_vfx::flame_sheet::{flame_cell_uv, flame_sheet_image};
use crate::render::weather_vfx::cloud_sheets::soft_puff_image;

#[derive(Component)]
pub struct PixelWorldFireLayer;

#[derive(Default)]
struct FirePass {
    material: Option<Handle<StandardMaterial>>,
    mesh: Option<Handle<Mesh>>,
    entity: Option<Entity>,
}

pub(crate) struct FireLayerState {
    glow: FirePass,
    smoke: FirePass,
}

impl FromWorld for FireLayerState {
    fn from_world(world: &mut World) -> Self {
        let puff = world.get_resource_mut::<Assets<Image>>().map(|mut images| images.add(soft_puff_image()));
        let flames = world.get_resource_mut::<Assets<Image>>().map(|mut images| images.add(flame_sheet_image()));
        let mut pass = |alpha_mode, unlit, sprite: Option<Handle<Image>>| FirePass {
            material: world.get_resource_mut::<Assets<StandardMaterial>>().map(|mut materials| {
                materials.add(StandardMaterial {
                    base_color: Color::WHITE,
                    unlit,
                    base_color_texture: sprite.clone(),
                    alpha_mode,
                    perceptual_roughness: 1.0,
                    reflectance: 0.0,
                    double_sided: true,
                    cull_mode: None,
                    fog_enabled: false,
                    ..default()
                })
            }),
            ..default()
        };
        Self { glow: pass(AlphaMode::Add, true, flames), smoke: pass(AlphaMode::Blend, false, puff) }
    }
}

/// Widest half-edge, in tiles, still drawn as a crisp spark.
const SPARK_HALF_MAX: f32 = 0.05;

/// Smoke rows (class 0.75) and atmosphere garnish (class 1.0) blend; the rest glow.
#[inline]
fn is_smoke(row: &GpuParticleInstance) -> bool {
    row.ember_class_radius_smoke.y > 0.5
}

/// Licks of flame get a tongue; flashes (full heat) and glows stay round.
#[inline]
fn is_flame_tongue(row: &GpuParticleInstance) -> bool {
    row.ember_class_radius_smoke.y == crate::render::particle_domains::FLARE_FLAME_CLASS && row.world_xyz_heat.w < 0.99
}

/// Billboard quads for the rows of one pass, standing on the voxel surface.
pub(crate) fn build_fire_mesh(
    rows: &[GpuParticleInstance],
    smoke: bool,
    cam: &PixelWorldCameraFrame,
    field: &PixelWorldTerrainField,
) -> MeshBuf {
    let mut buf = MeshBuf::default();
    // Keep tiny embers readable at any zoom (view runs 1.5–64 px per tile).
    let min_half = (cam.eye.y - cam.focus_height).max(6.0) * 0.0025;
    for (nth, row) in rows.iter().filter(|r| is_smoke(r) == smoke).enumerate() {
        let alpha = row.ember_class_radius_smoke.x.clamp(0.0, 1.0);
        if alpha <= 0.01 {
            continue;
        }
        let (ground, height_m) = particle_ground_and_height_m(row);
        let Some(floor) = field.surface_at(ground) else {
            continue;
        };
        let p = tile_to_world3(ground, floor + height_m * field.units_per_metre.max(1e-4));
        let to_eye = cam.eye - p;
        let right = to_eye.cross(Vec3::Y).normalize_or_zero();
        if right == Vec3::ZERO {
            continue;
        }
        let up = right.cross(to_eye).normalize_or_zero();
        let half = row.ember_class_radius_smoke.z.abs().max(min_half);
        let (r, u) = (right * half, up * half * if smoke { 1.0 } else { 1.6 });
        let (heat, tint_id) = if smoke {
            crate::render::fire_vfx::pack::decode_smoke_tint(row.world_xyz_heat.w)
        } else {
            (row.world_xyz_heat.w.clamp(0.0, 1.0), 0)
        };
        let tint = if smoke {
            // Collapse dust takes its colour from the destroyed structure's material.
            let [r, g, b] = if tint_id == crate::render::particle_domains::EXHAUST_STEAM_TINT {
                [0.92, 0.93, 0.95]
            } else if tint_id == crate::render::particle_domains::EXHAUST_SOOT_TINT {
                [0.05, 0.047, 0.045]
            } else if tint_id == crate::render::particle_domains::FIREBALL_TINT {
                // Yellow-orange while hot, dull red as it cools. Brighter than any lit surface.
                [0.7 + 1.5 * heat, 0.08 + 0.85 * heat * heat, 0.02 + 0.10 * heat * heat]
            } else {
                crate::construction::SiteMaterial::from_tint_id(tint_id)
                    .map_or([0.30, 0.29, 0.28], |m| m.dust_rgb())
            };
            let solid = if tint_id == crate::render::particle_domains::FIREBALL_TINT { 1.0 } else { 0.55 };
            [r, g, b, alpha * solid]
        } else {
            // Deep red → orange → yellow-white with heat; additive, so alpha scales the glow.
            [1.0, 0.25 + 0.6 * heat, 0.04 + 0.35 * heat * heat, alpha]
        };
        // Sparks stay crisp (the solid middle of the puff); smoke and flare flames get its soft edge.
        // Flames wider than a spark are soft too, or they stand there as plain squares.
        let soft = smoke || row.ember_class_radius_smoke.z > SPARK_HALF_MAX;
        let uv = if smoke {
            [Vec2::Y, Vec2::ONE, Vec2::X, Vec2::ZERO]
        } else if soft {
            flame_cell_uv(is_flame_tongue(row).then_some(nth as u32))
        } else {
            [(flame_cell_uv(None)[0] + flame_cell_uv(None)[2]) * 0.5; 4]
        };
        buf.quad([p - r - u, p + r - u, p + r + u, p - r + u], to_eye.normalize_or_zero(), uv, tint);
    }
    buf
}

fn sync_pass(
    commands: &mut Commands,
    pass: &mut FirePass,
    buf: MeshBuf,
    meshes: &mut Assets<Mesh>,
) {
    let drawable = !buf.is_empty() && crate::render::upload_layer_mesh(meshes, &mut pass.mesh, buf.into_mesh());
    let vis = if drawable { Visibility::Inherited } else { Visibility::Hidden };
    let (Some(mesh), Some(material)) = (pass.mesh.clone(), pass.material.clone()) else {
        return;
    };
    match pass.entity {
        Some(e) => {
            commands.entity(e).try_insert((Mesh3d(mesh), vis));
        }
        None => {
            pass.entity = Some(
                commands
                    .spawn((
                        PixelWorldFireLayer,
                        Mesh3d(mesh),
                        MeshMaterial3d(material),
                        Transform::IDENTITY,
                        vis,
                        // Billboards rebuilt around the camera every frame; stored bounds go stale.
                        NoFrustumCulling,
                        NotShadowCaster,
                        RenderLayers::layer(PIXEL_WORLD_RENDER_LAYER),
                        Pickable::IGNORE,
                    ))
                    .id(),
            );
        }
    }
}

fn hide(commands: &mut Commands, pass: &FirePass) {
    if let Some(e) = pass.entity {
        commands.entity(e).try_insert(Visibility::Hidden);
    }
}

/// Draw the fire rows in the voxel view; hidden otherwise (top-down keeps its Core2d pass).
pub(crate) fn sync_pixel_world_fire(
    mut commands: Commands,
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    frame: Option<Res<WorldFireParticleFrame>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut state: Local<FireLayerState>,
) {
    let on = mode.as_deref().is_some_and(|m| m.is_pixel_world()) && cam.active && field.is_ready();
    let Some(frame) = frame.as_deref().filter(|f| on && !f.instances.is_empty()) else {
        hide(&mut commands, &state.glow);
        hide(&mut commands, &state.smoke);
        return;
    };
    let glow = build_fire_mesh(&frame.instances, false, &cam, &field);
    let smoke = build_fire_mesh(&frame.instances, true, &cam, &field);
    let FireLayerState { glow: g, smoke: s } = &mut *state;
    sync_pass(&mut commands, g, glow, &mut meshes);
    sync_pass(&mut commands, s, smoke, &mut meshes);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::Vec4;

    fn flat_field() -> PixelWorldTerrainField {
        let mut f = PixelWorldTerrainField::default();
        f.width = 8;
        f.height = 8;
        f.ground = vec![1.0; 64];
        f.water = vec![f32::NEG_INFINITY; 64];
        f.class = vec![Default::default(); 64];
        f.units_per_metre = 1.0 / 16.0;
        f
    }

    fn cam() -> PixelWorldCameraFrame {
        PixelWorldCameraFrame {
            active: true,
            eye: Vec3::new(4.0, 20.0, 12.0),
            focus: Vec2::new(4.0, 4.0),
            focus_height: 1.0,
            ..Default::default()
        }
    }

    fn row(x: f32, y: f32, class: f32, alpha: f32) -> GpuParticleInstance {
        GpuParticleInstance {
            world_xyz_heat: Vec4::new(x, y, 1.0, 0.8),
            ember_class_radius_smoke: Vec4::new(alpha, class, 0.2, 0.0),
        }
    }

    #[test]
    fn flame_and_smoke_rows_split_into_their_passes() {
        let rows = [row(3.5, 3.5, 0.0, 0.9), row(4.5, 3.5, 0.25, 0.7), row(3.5, 4.5, 0.75, 0.6)];
        let glow = build_fire_mesh(&rows, false, &cam(), &flat_field());
        let smoke = build_fire_mesh(&rows, true, &cam(), &flat_field());
        assert_eq!(glow.positions.len(), 8, "one quad per flame/ember row");
        assert_eq!(smoke.positions.len(), 4, "one quad per smoke row");
        assert!(glow.positions.iter().all(|p| p[1] >= 1.0 - 0.5), "stands on the voxel surface");
    }

    #[test]
    fn faded_and_off_world_rows_draw_nothing() {
        let rows = [row(3.5, 3.5, 0.0, 0.0), row(-40.0, 3.5, 0.0, 0.9)];
        assert!(build_fire_mesh(&rows, false, &cam(), &flat_field()).is_empty());
    }
}
