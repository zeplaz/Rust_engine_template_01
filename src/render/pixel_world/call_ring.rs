//! The edge of a fire call in the voxel view: one solid line on the ground, nothing inside.
//!
//! It lies flat on the land and is drawn opaque with depth, so buildings, trucks, flames and smoke
//! stand in front of it. Read only: [`FireCallRings`] says where.

use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::field::PixelWorldTerrainField;
use super::layers::layer;
use super::terrain::MeshBuf;
use super::tile_to_world3;
use crate::gui::hud::emergency_panel::FireCallRings;
use crate::gui::WorldPresentationMode;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

const WIDTH_M: f32 = 1.6;
/// Clear of road surfaces and markings (tiles).
const LIFT: f32 = 0.05;
/// Length of one piece of the line (m): short enough to follow the land.
const PIECE_M: f32 = 4.0;
const RING_RGB: [f32; 3] = [0.95, 0.16, 0.05];

fn ring_mesh(rings: &[(Vec2, f32)], field: &PixelWorldTerrainField) -> MeshBuf {
    let mut buf = MeshBuf::default();
    let color = [RING_RGB[0], RING_RGB[1], RING_RGB[2], 1.0];
    for &(centre_m, radius_m) in rings {
        let pieces = (std::f32::consts::TAU * radius_m / PIECE_M).ceil().max(16.0) as u32;
        let at = |k: u32, r: f32| {
            let p = (centre_m + Vec2::from_angle(k as f32 / pieces as f32 * std::f32::consts::TAU) * r) / TILE_METRES_GAMEPLAY;
            field.surface_at(p).map(|h| tile_to_world3(p, h + LIFT))
        };
        let (inner, outer) = (radius_m - WIDTH_M * 0.5, radius_m + WIDTH_M * 0.5);
        for k in 0..pieces {
            // Off the map there is no ground to draw on.
            let (Some(a), Some(b), Some(c), Some(d)) = (at(k, inner), at(k, outer), at(k + 1, outer), at(k + 1, inner)) else { continue };
            buf.quad([a, b, c, d], Vec3::Y, [Vec2::ZERO; 4], color);
        }
    }
    buf
}

/// Sole writer of the ring entity. Redraws when a ring or the ground changes.
pub(crate) fn sync_fire_call_rings(
    mut commands: Commands,
    mode: Option<Res<WorldPresentationMode>>,
    field: Res<PixelWorldTerrainField>,
    rings: Option<Res<FireCallRings>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut state: Local<(Option<Handle<Mesh>>, Option<Entity>, bool)>,
) {
    let on = mode.as_deref().is_some_and(|m| m.is_pixel_world()) && field.is_ready();
    let Some(rings) = rings.filter(|r| on && !r.0.is_empty()) else {
        if let (Some(e), true) = (state.1, state.2) {
            commands.entity(e).try_insert(Visibility::Hidden);
        }
        state.2 = false;
        return;
    };
    if state.2 && !rings.is_changed() && !field.is_changed() {
        return;
    }
    let buf = ring_mesh(&rings.0, &field);
    if buf.is_empty() || !crate::render::upload_layer_mesh(&mut meshes, &mut state.0, buf.into_mesh()) {
        return;
    }
    let Some(mesh) = state.0.clone() else { return };
    state.2 = true;
    if let Some(e) = state.1 {
        commands.entity(e).try_insert((Mesh3d(mesh), Visibility::Inherited));
        return;
    }
    let material = materials.add(StandardMaterial { base_color: Color::WHITE, unlit: true, double_sided: true, cull_mode: None, ..default() });
    let ring = (Mesh3d(mesh), MeshMaterial3d(material), Transform::IDENTITY, Visibility::Inherited);
    state.1 = Some(commands.spawn((ring, NoFrustumCulling, NotShadowCaster, layer(), Pickable::IGNORE, Name::new("fire_call_rings"))).id());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_is_a_solid_line_at_its_radius_with_nothing_inside() {
        let mut field = PixelWorldTerrainField::default();
        (field.width, field.height) = (24, 24);
        field.ground = vec![1.0; 576];
        field.water = vec![f32::NEG_INFINITY; 576];
        field.class = vec![Default::default(); 576];
        let centre = Vec2::splat(12.0 * TILE_METRES_GAMEPLAY);
        let buf = ring_mesh(&[(centre, 80.0)], &field);
        let middle = tile_to_world3(centre / TILE_METRES_GAMEPLAY, 0.0);
        let tile = tile_to_world3(Vec2::X, 0.0).distance(tile_to_world3(Vec2::ZERO, 0.0));
        assert!(!buf.positions.is_empty());
        for (p, c) in buf.positions.iter().zip(&buf.colors) {
            let away = Vec2::new(p[0] - middle.x, p[2] - middle.z).length() / tile * TILE_METRES_GAMEPLAY;
            assert!((away - 80.0).abs() <= WIDTH_M, "{away}");
            assert_eq!(c[3], 1.0);
        }
    }
}
